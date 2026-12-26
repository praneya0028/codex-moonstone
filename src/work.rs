//! Every step in full. While Codex works, the short rows it leaves for its steps become whole ones: every command with what it printed, every
//! change with its lines, how long it took and how it ended. They stand in the chat itself, between your message and what Codex says next.
//! All other rows stay the ones of Codex. They only move down when a step needs the room.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::color::{Color, Theme};
use crate::grid::*;
use crate::ink;
use crate::keys;
use crate::motion::Motion;
use crate::screen::Screen;
use crate::session::{Kind, Row, Session, Step, Turn};

/// Rows the wheel moves at once.
const WHEEL: usize = 3;
const WIDEST: usize = 150;
/// A step unrolls row by row, and a long one not longer than this.
const ROW_MS: i64 = 16;
const UNROLLS_MS: std::ops::RangeInclusive<i64> = 120..=450;
/// Rows of a step that is not opened: what it printed, the same when it failed, what a tool answered and the rest of a long command.
const SHOWN: (usize, usize) = (2, 5);
const SHOWN_BAD: (usize, usize) = (3, 10);
const SHOWN_TOOL: (usize, usize) = (3, 2);
const SHOWN_COMMAND: usize = 3;
const LETTERS: usize = 24;
/// Rows that are ready above what you see.
const AHEAD: usize = 200;
const SPINNER: [char; 4] = ['◐', '◓', '◑', '◒'];

/// What a row of Codex begins.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Step,
    Text,
    Working,
    /// `Worked for 9s`, with all steps folded into it.
    Finished,
    Other,
}

/// What stands in a row of the window.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Source {
    #[default]
    Free,
    Native(usize),
    /// A step, and whether a click there opens it.
    Step(usize, bool),
    /// A click opens or closes the steps of this turn.
    Turn(usize),
}

/// Rows keep their name while everything around them grows: whose they are, and which one of them.
type Tag = (usize, usize);

struct Card {
    /// Whether a click on this row opens or closes the step.
    rows: Vec<(Vec<Cell>, bool)>,
}

type Key = (usize, usize, bool, Option<Color>, Color);

#[derive(Default)]
pub struct Work {
    pub is_on: bool,
    pub session: Session,
    /// Steps and turns that stand the other way than they usually do.
    toggled: HashSet<usize>,
    /// Rows between the end and what you see, and how many there can be.
    offset: usize,
    most: usize,
    /// A row that stays where it is on the screen.
    anchor: Option<(Tag, usize)>,
    /// How far Codex itself is scrolled back, and how far a page key goes.
    back: usize,
    page: usize,
    /// The first row of the chat is on the screen, so Codex has nothing to scroll back to.
    is_whole: bool,
    can_go_back: bool,
    /// Your message stands in the first row, and this is how far it is up to it.
    pinned: Option<usize>,
    /// Codex folds the steps of a finished turn.
    is_folding: bool,
    /// First column, columns and rows of the chat, while the view is there.
    region: Option<(usize, usize, usize)>,
    sources: Vec<Source>,
    tags: Vec<Tag>,
    /// The rows that open the steps of a finished turn.
    folds: Vec<(usize, usize)>,
    cards: HashMap<usize, (Key, Rc<Card>)>,
    /// Your messages and what Codex said, as they looked in the chat, for these colors.
    seen: HashMap<usize, Vec<Vec<Cell>>>,
    seen_in: (Option<Color>, Color),
    /// The rows with the time of finished turns.
    times: HashMap<usize, Vec<Cell>>,
}

/// What the painter knows about the chat.
pub struct Chat<'a> {
    pub left: usize,
    pub wide: usize,
    /// Rows above the input box or a question.
    pub end: usize,
    /// First and last row of your messages, the newest first.
    pub messages: Vec<(usize, usize)>,
    pub parts: &'a [(usize, Part)],
    pub text: &'a [Vec<char>],
    /// The first row of the chat is on the screen.
    pub is_whole: bool,
    pub needs_you: bool,
    /// A thin line ties everything together.
    pub has_track: bool,
}

enum Line {
    Native(usize),
    Own(Rc<Card>, usize),
    Copy(Vec<Cell>),
    Going(usize),
    Blank,
}

struct Item {
    line: Line,
    source: Source,
    tag: Tag,
    /// The thin line that ties a turn together goes on here.
    is_tied: bool,
}

impl Item {
    fn native(y: usize, tag: Tag) -> Item {
        Item { line: Line::Native(y), source: Source::Native(y), tag, is_tied: false }
    }

    fn blank(is_tied: bool) -> Item {
        Item { line: Line::Blank, source: Source::Free, tag: Tag::default(), is_tied }
    }
}

/// The rows of one turn on the screen of Codex, with your message on top when it is still there.
struct Stretch {
    turn: Option<usize>,
    message: Option<(usize, usize)>,
    start: usize,
    end: usize,
}

fn letters(text: impl Iterator<Item = char>) -> Vec<char> {
    text.filter(|ch| ch.is_alphanumeric()).take(LETTERS).collect()
}

/// Codex shows the start of this text here.
fn is_start(shown: &[char], text: &[char]) -> bool {
    let count = shown.len().min(text.len());
    // One or two letters say nothing, unless there are no more.
    count > 0 && (count > 2 || shown.len() == text.len()) && shown[..count] == text[..count]
}

fn clock(ms: i64) -> String {
    match ms {
        ..1000 => format!("{ms} ms"),
        1000..60_000 => format!("{}.{} s", ms / 1000, ms / 100 % 10),
        _ => format!("{}:{:02}", ms / 60_000, ms / 1000 % 60),
    }
}

pub fn plural(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

/// Draws rows of a fixed width.
pub struct Pen<'a> {
    screen: &'a mut Screen,
    theme: &'a Theme,
    pub wide: usize,
}

impl<'a> Pen<'a> {
    pub fn new(screen: &'a mut Screen, theme: &'a Theme, wide: usize) -> Pen<'a> {
        Pen { screen, theme, wide }
    }

    pub fn theme(&self) -> &'a Theme {
        self.theme
    }

    pub fn text(&mut self, text: &str, style: Cell) -> Vec<Cell> {
        self.screen.cells(text).into_iter().map(|cell| Cell { fg: style.fg, bg: style.bg, at: style.at, ..cell }).collect()
    }

    pub fn parts(&mut self, parts: Vec<(&str, Cell)>) -> Vec<Cell> {
        // The colors come after the letters, so a letter made of several signs is never torn apart.
        let all: String = parts.iter().map(|part| part.0).collect();
        let mut cells = self.screen.cells(&all);
        let (mut at, mut end, mut style, mut parts) = (0, 0, Cell::default(), parts.into_iter());
        for cell in &mut cells {
            while cell.width > 0 && at >= end {
                let Some(part) = parts.next() else { break };
                (end, style) = (end + part.0.len(), part.1);
            }
            if cell.width > 0 {
                at += self.screen.glyph(cell.glyph).map_or_else(|| char::from_u32(cell.glyph).map_or(1, char::len_utf8), str::len);
            }
            *cell = Cell { fg: style.fg, bg: style.bg, at: style.at, ..*cell };
        }
        cells
    }

    fn quiet(&self) -> Cell {
        Cell::default().fg(self.theme.palette.soft)
    }

    /// The bar behind the name of a step.
    fn bar(&self) -> Color {
        self.theme.background.zip(self.theme.message).map_or(Color::NONE, |(back, message)| back.mix(message, 0.8))
    }

    /// `$ npm test ······· ✓ 1.2 s`
    fn title(&mut self, name: Vec<Cell>, result: Vec<Cell>, bar: Color) -> Vec<Cell> {
        let room = self.wide.saturating_sub(result.len() + 6);
        let mut row = vec![Cell::default(); 2];
        row.push(Cell::default());
        row.extend(cut(&name, room, self.quiet()));
        row.resize(self.wide.saturating_sub(result.len() + 1), Cell::default());
        row.extend(result);
        row.resize(self.wide, Cell::default());
        for cell in &mut row[2..] {
            cell.bg = bar;
        }
        row
    }

    /// Rows below a name. An opened step breaks long lines, another one cuts them.
    fn body(&mut self, cells: Vec<Cell>, is_open: bool, rows: &mut Vec<(Vec<Cell>, bool)>) {
        let room = self.wide.saturating_sub(5).max(8);
        let row = |cells: &[Cell]| ([&[Cell::default(); 4], cells].concat(), false);
        if !is_open || cells.len() <= room {
            return rows.push(row(&cut(&cells, room, self.quiet())));
        }
        let mut rest = &cells[..];
        while !rest.is_empty() {
            let mut end = room.min(rest.len());
            // A wide character stays whole.
            while end > 1 && rest.get(end).is_some_and(|cell| cell.width == 0) {
                end -= 1;
            }
            rows.push(row(&rest[..end]));
            rest = &rest[end..];
        }
    }

    fn more(&mut self, count: usize, rows: &mut Vec<(Vec<Cell>, bool)>) {
        let text = self.text(&format!("    ··· {} · show all", plural(count, "more line")), Cell::default().fg(self.theme.palette.rule.mix(self.theme.palette.soft, 0.6)));
        rows.push((text, true));
    }

    fn output(&mut self, output: &[String], (head, tail): (usize, usize), is_open: bool, rows: &mut Vec<(Vec<Cell>, bool)>) {
        let color = match (self.theme.background, self.theme.foreground) {
            (Some(back), Some(front)) => front.mix(back, 0.22),
            _ => Color::NONE,
        };
        // One line more is not worth hiding.
        let is_cut = !is_open && output.len() > head + tail + 1;
        for (i, line) in output.iter().enumerate() {
            if is_cut && (head..output.len() - tail).contains(&i) {
                if i == head {
                    self.more(output.len() - head - tail, rows);
                }
                continue;
            }
            let cells = self.text(line, Cell::default().fg(color));
            self.body(cells, is_open, rows);
        }
    }

    pub fn change(&mut self, file: &str, changed: &[Row], most: usize, is_open: bool, rows: &mut Vec<(Vec<Cell>, bool)>) {
        let palette = self.theme.palette;
        let digits = changed.iter().flat_map(|row| [row.old, row.new]).flatten().max().unwrap_or(0).to_string().len();
        let fill = |color: Color, light: u32| if color.is_none() && self.theme.background.is_some() { Color::rgb(light) } else { color };
        let (added, removed) = (fill(palette.added, 0xdafbe1), fill(palette.removed, 0xffebe9));
        let marks = marked(changed);
        let count = if is_open || changed.len() <= most + 1 { changed.len() } else { most };
        for (i, row) in changed.iter().enumerate().take(count) {
            let (number, sign, bg, ink, strong) = match (row.old, row.new) {
                (None, None) => {
                    let dots = self.text("⋮", self.quiet());
                    self.body([vec![Cell::default(); digits - 1], dots].concat(), false, rows);
                    continue;
                }
                (Some(old), None) => (old, '−', removed, palette.minus, 0.28),
                (None, Some(new)) => (new, '+', added, palette.plus, 0.24),
                (_, Some(new)) => (new, ' ', Color::NONE, palette.soft, 0.0),
            };
            let gutter = self.text(&format!("{number:>digits$} {sign} "), Cell::default().fg(ink).bg(bg));
            let mut text = self.parts(ink::code(&row.text, file, self.theme));
            let mark = marks.get(&i).cloned().unwrap_or(0..0);
            for (x, cell) in text.iter_mut().enumerate() {
                cell.bg = if mark.contains(&x) && bg.is_rgb() { bg.mix(ink, strong) } else { bg };
            }
            let from = rows.len();
            self.body([gutter, text].concat(), is_open, rows);
            // The color of a changed line goes on to the edge.
            for (row, _) in &mut rows[from..] {
                row.resize(self.wide, Cell::default());
                row[3..].iter_mut().filter(|cell| cell.bg.is_none()).for_each(|cell| cell.bg = bg);
            }
        }
        if count < changed.len() {
            self.more(changed.len() - count, rows);
        }
    }

    /// What Codex said, when it was never seen as a whole on the screen.
    fn words(&mut self, text: &str) -> Vec<(Vec<Cell>, bool)> {
        let room = self.wide.saturating_sub(3).max(8);
        let mut rows = Vec::new();
        let mut is_code = false;
        for line in text.trim().lines() {
            let line = crate::session::clean(line);
            if line.trim_start().starts_with("```") {
                is_code = !is_code;
                continue;
            }
            let mut cells = Vec::new();
            let (mut is_name, mut is_bold) = (false, false);
            let mut rest = &line[..];
            while !rest.is_empty() {
                let end = if is_code { rest.len() } else { rest.find(['`', '*']).unwrap_or(rest.len()) };
                let style = Cell::default().at(if is_bold { BOLD } else { 0 }).fg(if is_name { self.theme.palette.code } else { Color::NONE });
                cells.extend(self.text(&rest[..end], style));
                rest = &rest[end..];
                if rest.starts_with("**") && !is_name {
                    (is_bold, rest) = (!is_bold, &rest[2..]);
                } else if rest.starts_with('`') {
                    (is_name, rest) = (!is_name, &rest[1..]);
                } else if rest.starts_with('*') {
                    cells.extend(self.text("*", style));
                    rest = &rest[1..];
                }
            }
            loop {
                let mut end = room.min(cells.len());
                if end < cells.len() {
                    end = cells[..end].iter().rposition(|cell| cell.is(' ')).filter(|at| *at > room / 3).map_or(end, |at| at + 1);
                }
                while end > 1 && cells.get(end).is_some_and(|cell| cell.width == 0) {
                    end -= 1;
                }
                let rest = cells.split_off(end);
                rows.push(([vec![Cell::default(); 2], cells].concat(), false));
                cells = rest;
                if cells.is_empty() {
                    break;
                }
            }
        }
        rows
    }

    fn card(&mut self, step: &Step, is_open: bool, most: usize, folder: &str) -> Card {
        let palette = self.theme.palette;
        let (quiet, bold, bar) = (self.quiet(), Cell::default().at(BOLD), self.bar());
        // What is over at once does not need a time.
        let took = step.took.map(|took| took.as_millis() as i64).filter(|ms| *ms >= 100).map(clock);
        let mut rows = Vec::new();
        match &step.kind {
            Kind::Command { line, output, code } => {
                let is_good = *code == Some(0);
                let result = match (code, &took) {
                    (Some(0), Some(took)) => format!("✓ {took}"),
                    (Some(0), None) => "✓".into(),
                    (Some(code), Some(took)) => format!("✗ exit {code} · {took}"),
                    (Some(code), None) => format!("✗ exit {code}"),
                    _ => "✗ stopped".into(),
                };
                let result = self.text(&result, Cell::default().fg(if is_good { palette.good } else { palette.bad }));
                let mut lines = line.lines().map(crate::session::clean).filter(|line| !line.trim().is_empty());
                let first = lines.next().unwrap_or_default();
                let name = [self.text("$ ", Cell::default().fg(palette.shell)), self.parts(ink::command(&first, self.theme))].concat();
                let is_long = name.len() > self.wide.saturating_sub(result.len() + 6);
                let title = self.title(name.clone(), result, bar);
                rows.push((title, true));
                if is_open && is_long {
                    self.body(name, true, &mut rows);
                }
                // The rest of a command with more than one line.
                let rest: Vec<String> = lines.collect();
                let shown = if is_open || rest.len() <= SHOWN_COMMAND + 1 { rest.len() } else { SHOWN_COMMAND };
                for line in &rest[..shown] {
                    let cells = self.parts(ink::command(line, self.theme));
                    self.body([vec![Cell::default(); 2], cells].concat(), is_open, &mut rows);
                }
                if shown < rest.len() {
                    self.more(rest.len() - shown, &mut rows);
                }
                self.output(output, if is_good { SHOWN } else { SHOWN_BAD }, is_open, &mut rows);
            }
            Kind::Look { line, output } => {
                let result = self.text(&if output.is_empty() { "nothing".into() } else { plural(output.len(), "line") }, quiet);
                let first = crate::session::clean(line.lines().next().unwrap_or_default());
                let mut name = self.parts(ink::command(&first, self.theme));
                // Looking around is not what it is about.
                let fade = |cell: &mut Cell| *cell = Cell { fg: if cell.fg.is_none() { palette.soft } else { cell.fg.mix(palette.soft, 0.55) }, at: 0, ..*cell };
                name.iter_mut().for_each(fade);
                rows.push((self.title(name, result, Color::NONE), true));
                if is_open {
                    self.output(output, SHOWN, true, &mut rows);
                }
            }
            Kind::Change { verb, file, rows: changed } => {
                let (plus, minus) =
                    (changed.iter().filter(|row| row.old.is_none() && row.new.is_some()).count(), changed.iter().filter(|row| row.new.is_none() && row.old.is_some()).count());
                // `+2 −2 ━━━━━`
                let green = if plus + minus == 0 { 0 } else { (plus * 5).div_ceil(plus + minus).min(5 - usize::from(minus > 0 && plus < minus * 20)) };
                let mut result = self.text(&format!("+{plus}"), Cell::default().fg(palette.plus));
                result.extend(self.text(&format!(" −{minus} "), Cell::default().fg(palette.minus)));
                result.extend((0..5).map(|i| {
                    Cell::of('━').fg(if i < green {
                        palette.plus
                    } else if plus + minus > 0 {
                        palette.minus
                    } else {
                        palette.rule
                    })
                }));
                let short = file.replace(&format!("{folder}/"), "");
                let name = [self.text(&format!("{verb} "), quiet), self.text(&short, bold)].concat();
                rows.push((self.title(name, result, bar), true));
                self.change(&short, changed, most, is_open, &mut rows);
            }
            Kind::Tool { name, input, output, is_bad } => {
                let mark = format!("{}{}", if *is_bad { "✗" } else { "✓" }, took.map(|took| format!(" {took}")).unwrap_or_default());
                let result = self.text(&mark, Cell::default().fg(if *is_bad { palette.bad } else { palette.good }));
                let words = [self.text(&format!("{name}  "), Cell::default().fg(palette.menu).at(BOLD)), self.text(input, quiet)].concat();
                let is_long = words.len() > self.wide.saturating_sub(result.len() + 6);
                rows.push((self.title(words.clone(), result, bar), true));
                if is_open && is_long {
                    self.body(words, true, &mut rows);
                }
                self.output(output, SHOWN_TOOL, is_open, &mut rows);
            }
            Kind::Thought(text) => {
                let cells = self.text(text, quiet.at(ITALIC));
                rows.push(([vec![Cell::default(); 2], cut(&cells, self.wide.saturating_sub(3), quiet)].concat(), false));
            }
            Kind::Words(text) => rows = self.words(text),
            Kind::Plan(steps) => {
                for (text, is_done, is_now) in steps {
                    let (mark, color, style) = match (is_done, is_now) {
                        (true, _) => ("✓ ", palette.good, quiet),
                        (_, true) => ("● ", palette.menu, bold),
                        _ => ("○ ", palette.rule, Cell::default()),
                    };
                    let cells = [self.text(mark, Cell::default().fg(color)), self.text(text, style)].concat();
                    self.body(cells, true, &mut rows);
                }
            }
            Kind::Other { name, about } => {
                let words = [self.text(&format!("{name}  "), bold), self.text(&about.replace(&format!("{folder}/"), ""), quiet)].concat();
                rows.push((self.title(words, Vec::new(), Color::NONE), false));
            }
        }
        let good = palette.good;
        let color = match &step.kind {
            Kind::Command { code, .. } => Some(if *code == Some(0) { good } else { palette.bad }),
            Kind::Tool { is_bad, .. } => Some(if *is_bad { palette.bad } else { good }),
            Kind::Change { .. } | Kind::Plan(_) | Kind::Other { .. } => Some(good),
            Kind::Look { .. } => Some(palette.rule),
            Kind::Words(_) => Some(Color::NONE),
            Kind::Thought(_) => None,
        };
        if let (Some(color), Some((row, _))) = (color, rows.first_mut())
            && !row.is_empty()
        {
            row[0] = Cell::of('●').fg(color);
        }
        Card { rows }
    }
}

/// The part of a changed line that is really different, when one line took the place of another.
fn marked(rows: &[Row]) -> HashMap<usize, std::ops::Range<usize>> {
    let mut marks = HashMap::new();
    let mut i = 0;
    while i < rows.len() {
        let gone = rows[i..].iter().take_while(|row| row.new.is_none() && row.old.is_some()).count();
        let came = rows[i + gone..].iter().take_while(|row| row.old.is_none() && row.new.is_some()).count();
        for k in 0..if gone == came { gone } else { 0 } {
            let (old, new): (Vec<char>, Vec<char>) = (rows[i + k].text.chars().collect(), rows[i + gone + k].text.chars().collect());
            let same = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
            let end = old[same..].iter().rev().zip(new[same..].iter().rev()).take_while(|(a, b)| a == b).count();
            let is_simple = rows[i + k].text.is_ascii() && rows[i + gone + k].text.is_ascii();
            // When nearly all of it is new, marking it says nothing.
            if is_simple && (same + end) * 2 >= old.len().max(new.len()) {
                marks.insert(i + k, same..old.len() - end);
                marks.insert(i + gone + k, same..new.len() - end);
            }
        }
        i += (gone + came).max(1);
    }
    marks
}

impl Work {
    /// The chat shows them, or could as soon as Codex takes one.
    pub fn is_there(&self) -> bool {
        self.is_on && self.session.is_known()
    }

    #[cfg(test)]
    pub fn is_shown(&self) -> bool {
        self.region.is_some()
    }

    /// The files that changed in the newest turn, the last one first, when the session file is known.
    pub fn changes(&self, folder: &str) -> Option<Vec<String>> {
        let turn = self.session.turns.last().filter(|_| self.is_there())?;
        let mut files: Vec<String> = Vec::new();
        for step in turn.steps.iter().rev() {
            if let Kind::Change { file, .. } = &step.kind {
                let file = file.replace(&format!("{folder}/"), "");
                if !files.contains(&file) {
                    files.push(file);
                }
            }
        }
        Some(files)
    }

    /// What Codex does right now.
    pub fn doing(&self) -> Option<&str> {
        self.session.turns.last().filter(|turn| self.is_there() && !turn.is_done).and_then(|turn| turn.going.last()).map(|going| going.what.as_str())
    }

    /// Nothing to show right now.
    pub fn rest(&mut self) {
        self.region = None;
        self.folds.clear();
    }

    /// Steps for a test, whatever is on the screen.
    #[cfg(test)]
    pub fn example(seed: usize) -> Work {
        Work { is_on: true, session: Session::example(seed), toggled: HashSet::from([1]), ..Work::default() }
    }

    /// You sent something, so the newest is what you want to see.
    pub fn sent(&mut self) {
        (self.offset, self.back, self.anchor) = (0, 0, None);
    }

    /// Opens or closes a step or a whole turn.
    fn toggle(&mut self, id: usize) {
        if !self.toggled.remove(&id) {
            self.toggled.insert(id);
        }
    }

    pub fn turn_around(&mut self) {
        self.is_on = !self.is_on;
        (self.offset, self.back, self.anchor) = (0, 0, None);
    }

    /// Where a row of Codex stands now.
    pub fn row_of(&self, native: usize) -> Option<usize> {
        match self.region {
            Some((_, _, rows)) if native < rows => self.sources.iter().position(|source| *source == Source::Native(native)),
            _ => Some(native),
        }
    }

    /// What you do with the mouse and the page keys. Returns what is for Codex, which only knows its own rows. `is_chat` is false while
    /// something else of Codex is open, such as a list with pages of its own.
    pub fn handle(&mut self, input: &[u8], is_chat: bool) -> (Vec<u8>, bool) {
        if !self.is_on || !is_chat && self.region.is_none() {
            return (input.into(), false);
        }
        let (mut rest, mut changed) = (Vec::with_capacity(input.len()), false);
        for part in keys::parts(input) {
            let page = self.page.max(1);
            let mouse = keys::mouse(part);
            let is_inside = |mouse: &keys::Mouse| self.region.is_none_or(|(left, wide, rows)| mouse.y < rows && (left..left + wide).contains(&mouse.x));
            let way = keys::page(part).map(|is_up| (is_up, page)).or(mouse.filter(is_inside).and_then(|mouse| mouse.wheel()).map(|is_up| (is_up, WHEEL)));
            if let Some((is_up, count)) = way {
                if self.scroll(is_up, count) {
                    changed = true;
                } else {
                    rest.extend_from_slice(part);
                }
                continue;
            }
            let Some(mouse) = mouse.filter(|mouse| is_inside(mouse) && (self.region.is_some() || !self.folds.is_empty())) else {
                rest.extend_from_slice(part);
                continue;
            };
            if let Some((_, id)) = self.folds.iter().find(|fold| fold.0 == mouse.y).filter(|_| mouse.is_left_down()) {
                let id = *id;
                self.toggle(id);
                self.offset = 0;
                changed = true;
                continue;
            }
            if self.region.is_none() {
                rest.extend_from_slice(part);
                continue;
            }
            if let Some(offset) = self.pinned.filter(|_| mouse.y == 0 && mouse.is_left_down()) {
                (self.offset, self.anchor, changed) = (offset, None, true);
                continue;
            }
            match self.sources.get(mouse.y).copied().unwrap_or_default() {
                Source::Native(y) => rest.extend(keys::at_row(part, y)),
                Source::Step(id, true) | Source::Turn(id) if mouse.is_left_down() => {
                    self.anchor = self.tags.get(mouse.y).map(|tag| (*tag, mouse.y));
                    self.toggle(id);
                    changed = true;
                }
                // Codex has to know that the button is up again.
                _ if mouse.is_up() => {
                    let near = |native: &usize| self.sources.iter().position(|source| *source == Source::Native(*native)).map_or(usize::MAX, |y| y.abs_diff(mouse.y));
                    let y = self.sources.iter().filter_map(|source| if let Source::Native(y) = source { Some(*y) } else { None }).min_by_key(near);
                    rest.extend(keys::at_row(part, y.unwrap_or(0)));
                }
                _ => {}
            }
        }
        (rest, changed)
    }

    /// Returns false when this is for Codex.
    fn scroll(&mut self, is_up: bool, count: usize) -> bool {
        let steps = count.div_ceil(WHEEL);
        if self.region.is_none() {
            let up = if self.is_whole { 0 } else { steps };
            self.back = if is_up { self.back + up } else { self.back.saturating_sub(steps) };
            if self.back == 0 && !is_up {
                // It goes on where it was left.
                self.offset = self.most;
            }
            return false;
        }
        match is_up {
            true if self.offset < self.most => (self.offset, self.anchor) = ((self.offset + count).min(self.most), None),
            // Everything before this turn is in the chat of Codex.
            true if self.can_go_back => {
                self.back = steps;
                return false;
            }
            // Below our end there is only Codex, and it knows best whether it is at its own.
            false if self.offset == 0 => return false,
            false => (self.offset, self.anchor) = (self.offset.saturating_sub(count), None),
            _ => {}
        }
        true
    }

    /// Unrolls the steps of every turn on the painted chat. Returns whether anything has moved.
    pub fn paint(&mut self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme, motion: &mut Motion, chat: &Chat, folder: &str) -> bool {
        self.rest();
        self.is_whole = chat.is_whole;
        if !self.is_on {
            return false;
        }
        let (cols, now, is_busy) = (canvas.cols, motion.now, motion.is_busy());
        let row_text = |y: usize| chat.text[y][chat.left..chat.left + chat.wide].iter();
        let is_blank = |y: usize| row_text(y).all(|ch| ch.is_whitespace());
        // Letters of any language, also those that are made of several signs.
        let words = |screen: &Screen, y: usize| screen.text(&screen.grid.row(y)[chat.left..chat.left + chat.wide]).chars().skip(2).collect::<String>();
        let said: Vec<String> = chat.messages.iter().map(|&(first, last)| (first..=last).map(|y| words(screen, y)).collect()).collect();
        self.session.follow(said.first().map(String::as_str), motion.since().filter(|_| is_busy), now);
        self.page = chat.end.saturating_sub(2);
        if self.session.is_searching() {
            motion.look_again();
        }
        if chat.is_whole && (0..chat.end).rev().take(3).all(is_blank) {
            // All of it is on the screen.
            self.back = 0;
        }
        // Codex says so when it is scrolled back.
        if (0..chat.end).rev().take(3).any(|y| words(screen, y).contains("↓ Back to bottom")) {
            self.back = self.back.max(1);
        }
        if !self.session.is_known() {
            return false;
        }
        // What belongs to turns that are gone is not needed any more. Later ones always have higher numbers.
        let oldest = self.session.turns[0].id;
        self.cards.retain(|id, _| *id >= oldest);
        self.seen.retain(|id, _| *id >= oldest);
        self.times.retain(|id, _| *id >= oldest);
        self.toggled.retain(|id| *id >= oldest);
        let colors = (theme.background, theme.palette.menu);
        if self.seen_in != colors {
            self.seen_in = colors;
            self.seen.clear();
            self.times.clear();
        }
        let stretches = stretches(chat, &self.session.turns_of(&said), self.session.turns.len());
        let newest = self.session.turns.len() - 1;
        let is_live = |stretch: &Stretch| {
            let is_last = stretch.end == chat.end && stretch.turn == Some(newest);
            is_busy && is_last && motion.since().is_some_and(|since| self.session.turns[newest].is_since(since))
        };
        // Which turns are in full.
        let mut plans = Vec::new();
        for stretch in &stretches {
            let Some(turn) = stretch.turn.map(|at| &self.session.turns[at]).filter(|turn| turn.count() > 0 || !turn.going.is_empty()) else {
                plans.push(None);
                continue;
            };
            let first = stretch.message.map_or(stretch.start, |message| message.1 + 1);
            // The same message can stand in another chat. A finished turn has to say something that the file knows.
            if !is_live(stretch) && !(first..stretch.end).any(|y| turn.says(&words(screen, y))) {
                plans.push(None);
                continue;
            }
            let find = |wanted: Part| chat.parts.iter().find(|(y, part)| *part == wanted && (first..stretch.end).contains(y)).map(|part| part.0);
            let (finished, has_short, is_live) = (find(Part::Finished), find(Part::Step).is_some(), is_live(stretch));
            // Codex puts a mark in front of a row that it can open.
            let folded = finished.filter(|&row| matches!(chat.text[row][chat.left], '▸' | '▾'));
            if !is_live && finished.is_some() {
                self.is_folding = folded.is_some();
            }
            let is_full = is_live || (has_short || finished.is_some() && folded.is_none()) != self.toggled.contains(&turn.id);
            if let Some(row) = finished.filter(|_| !is_live && turn.count() > 0) {
                self.folds.push((row, turn.id));
                let first = row * cols + chat.left;
                self.times.insert(turn.id, canvas.cells[first..first + chat.wide].to_vec());
                summary(canvas, screen, theme, chat, row, &turn.steps, is_full);
            }
            plans.push((is_full && turn.count() + turn.going.len() > 0).then_some(Plan {
                first: folded.map_or(first, |row| row + 1),
                is_replaced: folded.is_none() || has_short,
                is_live,
            }));
        }
        // Some underlines can only be drawn by Codex, so nothing can take their place.
        let place = |y: usize| y * cols + chat.left..y * cols + chat.left + chat.wide;
        let is_locked = || (0..chat.end).any(|y| screen.grid.cells[place(y)].iter().any(|cell| cell.has(LOCKED)));
        if self.back > 0 || plans.iter().all(Option::is_none) || is_locked() {
            return false;
        }
        let old: Vec<Vec<Cell>> = (0..chat.end).map(|y| canvas.cells[place(y)].to_vec()).collect();
        let mut maker = Maker {
            pen: Pen { screen, theme, wide: chat.wide.min(WIDEST) },
            chat,
            old: &old,
            cards: &mut self.cards,
            seen: &mut self.seen,
            times: &self.times,
            toggled: &self.toggled,
            folder,
            // It does not depend on the height of the input box, which changes while you type.
            most: (canvas.rows / 2).clamp(8, 30),
            motion,
        };
        let mut items: Vec<Item> = Vec::new();
        // Where every turn begins.
        let mut heads: Vec<(usize, usize)> = Vec::new();
        for (stretch, plan) in stretches.iter().zip(&plans) {
            let turn = stretch.turn.map(|at| &self.session.turns[at]);
            if let (Some(turn), Some((first, last))) = (turn, stretch.message) {
                maker.seen.insert(turn.id, old[first..=last].to_vec());
            }
            match (plan, turn) {
                (Some(plan), Some(turn)) => {
                    heads.push((items.len(), turn.id));
                    maker.full(turn, stretch, plan, &mut items);
                }
                // The rest of a message in the first rows belongs to it.
                _ => items.extend((if stretch.message.is_none() { 0 } else { stretch.start }..stretch.end).map(|y| Item::native(y, (0, y)))),
            }
        }
        while items.last().is_some_and(|item| matches!(item.line, Line::Blank) || matches!(item.line, Line::Native(y) if is_blank(y))) {
            items.pop();
        }
        items.push(Item::blank(false));
        // What has left the screen of Codex is still there when you scroll, as far as you go.
        let mut first = stretches.iter().zip(&plans).next().and_then(|(stretch, plan)| stretch.turn.filter(|_| stretch.message.is_none() && plan.is_some()));
        let is_own_start = first.is_some();
        while let Some(at) = first.and_then(|at| at.checked_sub(1)).filter(|_| items.len() < chat.end + self.offset + AHEAD) {
            let mut earlier = Vec::new();
            maker.earlier(&self.session.turns[at], self.is_folding, &mut earlier);
            heads.iter_mut().for_each(|head| head.0 += earlier.len());
            heads.insert(0, (0, self.session.turns[at].id));
            items.splice(0..0, earlier);
            first = Some(at);
        }

        self.most = items.len().saturating_sub(chat.end);
        if let Some((tag, y)) = self.anchor
            && let Some(at) = items.iter().position(|item| item.tag == tag)
        {
            // What you read stays where it is while more comes in below.
            self.offset = (self.most + y).saturating_sub(at);
        }
        self.offset = self.offset.min(self.most);
        // Above the first turn that is known there is only the chat of Codex.
        self.can_go_back = !chat.is_whole && (!is_own_start || first == Some(0) && !self.session.is_whole);
        let start = self.most - self.offset;
        self.sources = (0..chat.end).map(|y| items.get(start + y).map_or(Source::Free, |item| item.source)).collect();
        self.tags = (0..chat.end).map(|y| items.get(start + y).map_or(Tag::default(), |item| item.tag)).collect();
        self.anchor = self.tags.iter().position(|tag| tag.0 > 0).filter(|_| self.offset > 0).map(|y| (self.tags[y], y));
        let Maker { mut pen, motion, .. } = maker;
        let bar = pen.bar();
        let palette = theme.palette;
        let track = theme.background.map_or(palette.rule, |back| back.mix(palette.rule, 0.7));
        for y in 0..chat.end {
            let mut row = vec![Cell::default(); chat.wide];
            if let Some(item) = items.get(start + y) {
                let going;
                let cells: &[Cell] = match &item.line {
                    Line::Native(y) => &old[*y],
                    Line::Own(card, k) => &card.rows[*k].0,
                    Line::Copy(cells) => cells,
                    Line::Going(i) => {
                        going = self::going(&mut pen, &self.session.turns[newest].going[*i], motion, bar, chat.needs_you);
                        &going
                    }
                    Line::Blank => &[],
                };
                let count = cells.len().min(chat.wide);
                row[..count].copy_from_slice(&cells[..count]);
                if item.is_tied && chat.has_track && row[0].is(' ') {
                    let light = if is_busy { motion.flow(y) } else { 0.0 };
                    row[0] = Cell::of('│').fg(track.mix(theme.glow(y as f64 / 40.0), light));
                }
                if let Line::Going(_) = item.line {
                    row[0] = Cell::of(if motion.still { SPINNER[0] } else { SPINNER[(now / 120) as usize % SPINNER.len()] }).fg(motion.shimmer(theme, 0));
                    motion.look_again();
                }
            }
            canvas.cells[place(y)].copy_from_slice(&row);
        }
        if self.offset > 0 {
            let label = pen.text(&format!(" ↓ {} ", plural(self.offset, "more row")), Cell::default().fg(palette.menu).bg(theme.message.unwrap_or_default()));
            if label.len() + 2 < chat.wide {
                let from = place(chat.end - 1).end - label.len() - 1;
                canvas.cells[from..from + label.len()].copy_from_slice(&label);
            }
        }
        let sources = &self.sources;
        self.folds.retain_mut(|fold| sources.iter().position(|source| *source == Source::Native(fold.0)).map(|y| fold.0 = y).is_some());
        // The message of the turn you look at stays in sight.
        self.pinned = None;
        if let Some((at, id)) = heads.iter().rev().find(|head| head.0 <= start).filter(|head| start > head.0 + 1)
            && let Some(row) = self.seen.get(id).and_then(|rows| rows.iter().find(|row| row[0].is('❯')))
            && chat.end > 6
        {
            let count = row.len().min(chat.wide);
            canvas.cells[place(0)][..count].copy_from_slice(&row[..count]);
            (self.sources[0], self.tags[0], self.pinned) = (Source::Free, Tag::default(), Some(self.most - at));
        }
        self.region = Some((chat.left, chat.wide, chat.end));
        true
    }
}

/// How one turn is shown in full.
struct Plan {
    /// The first row of Codex below your message, or below the row that opens it.
    first: usize,
    /// The short steps of Codex are on the screen, and ours take their place.
    is_replaced: bool,
    is_live: bool,
}

/// The turns on the screen from top to bottom. Nothing is known about what stands above the first message, except that it belongs to the
/// turn before.
fn stretches(chat: &Chat, turns: &[Option<usize>], count: usize) -> Vec<Stretch> {
    let mut found = Vec::new();
    let mut end = chat.end;
    let mut before = count.checked_sub(1);
    for (&(first, last), turn) in chat.messages.iter().zip(turns) {
        // Codex keeps the message of the turn you look at in the first row, and a long one can be cut there.
        let is_cut = first == 0 && (last == 0 || turn.is_none());
        let turn = if is_cut { turn.or(before) } else { *turn };
        found.push(Stretch { turn, message: (!is_cut).then_some((first, last)), start: if is_cut { last + 1 } else { first }, end });
        end = first;
        before = turn.and_then(|at| at.checked_sub(1));
    }
    if end > 0 {
        found.push(Stretch { turn: before.filter(|_| !chat.is_whole), message: None, start: 0, end });
    }
    found.reverse();
    found
}

struct Maker<'a, 'b> {
    pen: Pen<'a>,
    chat: &'a Chat<'b>,
    old: &'a [Vec<Cell>],
    cards: &'a mut HashMap<usize, (Key, Rc<Card>)>,
    seen: &'a mut HashMap<usize, Vec<Vec<Cell>>>,
    times: &'a HashMap<usize, Vec<Cell>>,
    toggled: &'a HashSet<usize>,
    folder: &'a str,
    most: usize,
    motion: &'a mut Motion,
}

impl Maker<'_, '_> {
    /// Your message, when it has left the screen.
    fn message(&mut self, turn: &Turn, items: &mut Vec<Item>) {
        if self.seen.get(&turn.id).is_none_or(|rows| rows[0].len() != self.chat.wide) {
            let bar = self.pen.theme.message.unwrap_or_default();
            let mut rows: Vec<Vec<Cell>> = self.pen.words(&turn.message).into_iter().map(|row| row.0).collect();
            for (i, row) in rows.iter_mut().enumerate() {
                row.resize(self.chat.wide, Cell::default());
                if i == 0 {
                    row[0].set('❯');
                }
                row.iter_mut().for_each(|cell| cell.bg = bar);
            }
            let blank = vec![Cell::default(); self.chat.wide];
            self.seen.insert(turn.id, [vec![blank.clone()], rows, vec![blank]].concat());
        }
        items.extend(self.seen[&turn.id].iter().enumerate().map(|(k, row)| Item { line: Line::Copy(row.clone()), source: Source::Free, tag: (turn.id, k), is_tied: false }));
    }

    fn step(&mut self, step: &Step, is_live: bool, items: &mut Vec<Item>) {
        if let Kind::Words(_) = step.kind
            && let Some(rows) = self.seen.get(&step.id).filter(|rows| rows[0].len() == self.chat.wide)
        {
            items.extend(rows.iter().enumerate().map(|(k, row)| Item { line: Line::Copy(row.clone()), source: Source::Free, tag: (step.id, k), is_tied: false }));
            return;
        }
        let is_open = self.toggled.contains(&step.id);
        let theme = self.pen.theme;
        let key = (self.pen.wide, self.most, is_open, theme.background, theme.palette.menu);
        if self.cards.get(&step.id).is_none_or(|(old, _)| *old != key) {
            let card = Rc::new(self.pen.card(step, is_open, self.most, self.folder));
            self.cards.insert(step.id, (key, card));
        }
        let card = self.cards[&step.id].1.clone();
        // It unrolls when it arrives.
        let time = (card.rows.len() as i64 * ROW_MS).clamp(*UNROLLS_MS.start(), *UNROLLS_MS.end());
        let age = (self.motion.now - step.seen).max(0) as f64 / time as f64;
        let rows = if self.motion.still || age >= 1.0 || !is_live { card.rows.len() } else { ((1.0 - (1.0 - age).powi(2)) * card.rows.len() as f64).ceil().max(1.0) as usize };
        if rows < card.rows.len() {
            self.motion.look_again();
        }
        items.extend((0..rows).map(|k| Item { line: Line::Own(card.clone(), k), source: Source::Step(step.id, card.rows[k].1), tag: (step.id, k), is_tied: true }));
    }

    /// A turn that is on the screen of Codex. What Codex says there and the file does not know stays, whatever it is.
    fn full(&mut self, turn: &Turn, stretch: &Stretch, plan: &Plan, items: &mut Vec<Item>) {
        let chat = self.chat;
        let text = |y: usize| chat.text[y][chat.left..chat.left + chat.wide].iter();
        if stretch.message.is_some() {
            items.extend((stretch.start..plan.first).map(|y| Item::native(y, (turn.id, y - stretch.start))));
        } else {
            self.message(turn, items);
        }
        items.push(Item::blank(true));
        // Which rows of Codex say what the file says too.
        let texts: Vec<(usize, Vec<char>)> = turn
            .steps
            .iter()
            .enumerate()
            .filter_map(|(i, step)| match &step.kind {
                Kind::Words(text) | Kind::Thought(text) => Some((i, letters(text.chars()))),
                _ => None,
            })
            .collect();
        let (mut known, mut kept, mut kept_before) = (HashMap::new(), Vec::new(), HashMap::new());
        let mut next = 0;
        for (part, first, last) in blocks(chat, plan.first, stretch.end, stretch.message.is_none()) {
            match part {
                // A short row only goes when one of our steps stands for it.
                Part::Step if plan.is_replaced && turn.has(&self.pen.screen.text(&self.pen.screen.grid.row(first)[chat.left..chat.left + chat.wide])) => {}
                Part::Text => {
                    let shown = letters(self.pen.screen.text(&self.pen.screen.grid.row(first)[chat.left..chat.left + chat.wide]).chars().skip(2));
                    match texts[next..].iter().position(|(_, text)| is_start(&shown, text)) {
                        Some(at) => {
                            known.insert(texts[next + at].0, first..=last);
                            // What stood before it stays before it.
                            kept_before.insert(texts[next + at].0, std::mem::take(&mut kept));
                            next += at + 1;
                        }
                        None => kept.push(first..=last),
                    }
                }
                _ => kept.push(first..=last),
            }
        }
        let mut before: Option<&Kind> = None;
        for (i, step) in turn.steps.iter().enumerate() {
            // Below a finished turn all rows of Codex stay together.
            if !plan.is_replaced && known.contains_key(&i) {
                continue;
            }
            for rows in kept_before.remove(&i).unwrap_or_default() {
                if before.is_some() {
                    items.push(Item::blank(true));
                }
                items.extend(rows.map(|y| Item::native(y, (0, y))));
                before = Some(&step.kind);
            }
            let is_close = |kind: &Kind| matches!(kind, Kind::Look { .. } | Kind::Thought(_));
            if before.is_some_and(|before| !(is_close(before) && is_close(&step.kind))) {
                items.push(Item::blank(true));
            }
            before = Some(&step.kind);
            if let (Kind::Words(_), Some(rows)) = (&step.kind, known.get(&i)) {
                self.seen.insert(step.id, rows.clone().map(|y| self.old[y].clone()).collect());
                items.extend(rows.clone().enumerate().map(|(k, y)| Item::native(y, (step.id, k))));
            } else {
                self.step(step, plan.is_live, items);
            }
        }
        if plan.is_live && !turn.going.is_empty() {
            if before.is_some_and(|kind| !matches!(kind, Kind::Look { .. })) {
                items.push(Item::blank(true));
            }
            items.extend((0..turn.going.len()).map(|i| Item { line: Line::Going(i), source: Source::Free, tag: Tag::default(), is_tied: true }));
        }
        if !plan.is_replaced {
            items.extend((plan.first..stretch.end).map(|y| Item::native(y, (0, y))));
            return;
        }
        for rows in kept {
            // Only one row between two of them, as Codex does it.
            items.push(Item::blank(true));
            // The busy row never goes up from where Codex has it.
            if chat.parts.contains(&(*rows.start(), Part::Working)) {
                items.resize_with(items.len().max(*rows.start()), || Item::blank(true));
            }
            items.extend(rows.map(|y| Item::native(y, (0, y))));
        }
        // The air above the next message.
        let is_blank = |y: &usize| text(*y).all(|ch| ch.is_whitespace());
        items.extend((plan.first..stretch.end).rev().take_while(is_blank).map(|y| Item::native(y, (0, y))));
    }

    /// A turn that has left the screen of Codex.
    fn earlier(&mut self, turn: &Turn, is_folding: bool, items: &mut Vec<Item>) {
        self.message(turn, items);
        let is_full = is_folding == self.toggled.contains(&turn.id);
        items.push(Item::blank(is_full && !is_folding));
        let time = (turn.count() > 0).then(|| {
            let known = self.times.get(&turn.id).map(|row| row[..row.iter().rposition(|cell| !cell.is(' ')).map_or(0, |x| x + 1)].to_vec());
            let label = known.unwrap_or_else(|| self.pen.text(if is_folding { "▸ Worked" } else { "☾ Worked" }, Cell::default().fg(self.pen.theme.palette.soft)));
            let label = [label, count(&mut self.pen, &turn.steps, is_full)].concat();
            Item { line: Line::Copy(label), source: Source::Turn(turn.id), tag: (turn.id, usize::MAX), is_tied: false }
        });
        let (above, below) = if is_folding { (time, None) } else { (None, time) };
        if let Some(time) = above {
            items.extend([time, Item::blank(is_full)]);
        }
        let last = turn.steps.iter().rposition(|step| matches!(step.kind, Kind::Words(_)));
        let mut before: Option<&Kind> = None;
        for (_, step) in turn.steps.iter().enumerate().filter(|(i, _)| is_full || Some(*i) == last) {
            let is_close = |kind: &Kind| matches!(kind, Kind::Look { .. } | Kind::Thought(_));
            if before.is_some_and(|before| !(is_close(before) && is_close(&step.kind))) {
                items.push(Item::blank(is_full));
            }
            before = Some(&step.kind);
            self.step(step, false, items);
        }
        if let Some(time) = below {
            items.extend([Item::blank(is_full), time]);
        }
        items.extend([Item::blank(false), Item::blank(false)]);
    }
}

/// `12 steps · 3 files +8 −3 · show`
fn count(pen: &mut Pen, steps: &[Step], is_open: bool) -> Vec<Cell> {
    let (mut files, mut plus, mut minus) = (HashSet::new(), 0, 0);
    for step in steps {
        if let Kind::Change { file, rows, .. } = &step.kind {
            files.insert(file);
            plus += rows.iter().filter(|row| row.old.is_none() && row.new.is_some()).count();
            minus += rows.iter().filter(|row| row.new.is_none() && row.old.is_some()).count();
        }
    }
    let count = steps.iter().filter(|step| step.is_work()).count();
    let palette = pen.theme.palette;
    let quiet = Cell::default().fg(palette.soft);
    let mut label = pen.text(&format!(" · {}", plural(count, "step")), quiet);
    if !files.is_empty() {
        label.extend(pen.text(&format!(" · {} ", plural(files.len(), "file")), quiet));
        label.extend(pen.text(&format!("+{plus} "), Cell::default().fg(palette.plus)));
        label.extend(pen.text(&format!("−{minus}"), Cell::default().fg(palette.minus)));
    }
    label.extend(pen.text(" · ", quiet));
    label.extend(pen.text(if is_open { "hide" } else { "show" }, Cell::default().fg(palette.menu)));
    label
}

/// Behind the row with the time.
fn summary(canvas: &mut Grid, screen: &mut Screen, theme: &Theme, chat: &Chat, row: usize, steps: &[Step], is_open: bool) {
    let label = count(&mut Pen { screen, theme, wide: chat.wide }, steps, is_open);
    let first = row * canvas.cols + chat.left;
    let cells = &mut canvas.cells[first..first + chat.wide];
    let end = cells.iter().rposition(|cell| !cell.is(' ')).map_or(0, |x| x + 1);
    if end + label.len() < chat.wide {
        cells[end..end + label.len()].copy_from_slice(&label);
    }
}

/// Something that runs right now, under a light that moves.
fn going(pen: &mut Pen, going: &crate::session::Going, motion: &Motion, bar: Color, needs_you: bool) -> Vec<Cell> {
    let theme = pen.theme;
    let palette = theme.palette;
    let first = crate::session::clean(going.what.lines().next().unwrap_or_default());
    let name =
        if going.is_command() { [pen.text("$ ", Cell::default().fg(palette.shell)), pen.parts(ink::command(&first, theme))].concat() } else { pen.text(&first, Cell::default()) };
    let ms = (motion.now - going.since).max(0);
    let result = if needs_you {
        pen.text("waits for you", Cell::default().fg(palette.bad))
    } else {
        pen.text(&format!("{}:{:02}", ms / 60_000, ms / 1000 % 60), Cell::default().fg(palette.menu))
    };
    let mut row = pen.title(name, result, bar);
    let wide = row.len();
    // Two neighbors share a color, so the light costs little to send.
    for (x, cell) in row.iter_mut().enumerate().skip(2).filter(|(_, cell)| cell.bg.is_rgb()) {
        let at = (x / 2 * 2) as f64 / wide as f64;
        cell.bg = cell.bg.mix(theme.glow(at), 0.06 + (motion.sweep(at) * 16.0).round() / 16.0 * 0.22);
    }
    row
}

/// The blocks of rows in this part of the chat: what each is, its first row and its last one with something in it.
fn blocks(chat: &Chat, from: usize, below: usize, is_cut: bool) -> Vec<(Part, usize, usize)> {
    let is_blank = |y: usize| chat.text[y][chat.left..chat.left + chat.wide].iter().all(|ch| ch.is_whitespace());
    let last = |first: usize, end: usize| (first..end).rev().find(|y| !is_blank(*y));
    let parts: Vec<(usize, Part)> = chat.parts.iter().copied().filter(|(y, _)| (from..below).contains(y)).collect();
    let mut blocks = Vec::new();
    let first = parts.first().map_or(below, |part| part.0);
    // The start of a long answer has left the screen. Above a step it can only be the end of something the file knows as a whole.
    let is_answer = !parts.iter().any(|part| matches!(part.1, Part::Step | Part::Working));
    if is_cut
        && is_answer
        && let Some(last) = last(from, first)
    {
        blocks.push((Part::Other, from, last));
    }
    for (i, (y, part)) in parts.iter().enumerate() {
        let end = parts.get(i + 1).map_or(below, |next| next.0);
        blocks.push((*part, *y, last(*y, end).unwrap_or(*y)));
    }
    blocks
}
