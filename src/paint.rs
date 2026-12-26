//! Turns a Codex screen into ours. One painter per part of the screen.
//!
//! The rules that keep it safe: a row stays a row; words from the model, from tools and in questions are never changed;
//! a label is only touched when Codex's own styling proves it is one; anything not recognised stays native.

use unicode_width::UnicodeWidthChar;

use crate::avatar::{self, Avatar};
use crate::color::{Color, Theme};
use crate::grid::*;
use crate::line::{Line, duration};
use crate::motion::Motion;
use crate::sidebar::{How, Step};
use crate::slash::Native;
use crate::sprite::Pose;
use crate::stage::{Look, Wish};
use crate::work::Part;

pub const INPUT_COLUMN: usize = 2;
const MIN_PANE: usize = 20;
const MAX_FOOTER_ROWS: usize = 5;
/// Columns of the small face.
const FACE: usize = 2;
const TAIL: usize = 24;
/// The live wave: its columns, in a wide window too, the free ones on its right, and how wide the box must be for it.
const PULSE: usize = 36;
const PULSE_WIDE: usize = 52;
const PULSE_GAP: usize = 2;
const PULSE_NEEDS: usize = 90;
/// The large reactor: rows that stay free, its most and least rows, and the line to each fact.
const CORE_KEEPS: usize = 16;
const CORE_ROWS: usize = 24;
const CORE_LEAST: usize = 12;
const FACT_LINE: usize = 6;
/// Most rows of the list above the box, and how much of the accent its chosen row gets.
pub const MENU_ROWS: usize = 14;
const MENU_TITLE: usize = 8;
const CHOSEN: f64 = 0.16;
/// Drawn as plain text everywhere. The usual ⏺ turns into a wide emoji in some terminals.
const BULLET: char = '●';
const MOON: char = '☾';
/// Codex's own diff colors, from its diff_render.rs.
const ADDED: [Color; 3] = [Color::rgb(0x213a2b), Color::rgb(0xdafbe1), Color::rgb(0xaceebb)];
const REMOVED: [Color; 3] = [Color::rgb(0x4a221d), Color::rgb(0xffebe9), Color::rgb(0xffcecb)];
const RED: Color = Color::palette(1);
const GREEN: Color = Color::palette(2);
const YELLOW: Color = Color::palette(3);
const WHITE: Color = Color::palette(7);
const CYAN: Color = Color::palette(6);
/// Codex's own accent, dark and light.
const ACCENT: [Color; 2] = [Color::rgb(0x63a8f8), Color::rgb(0xa4cdfb)];

const DONE_TOOLS: [&str; 10] = ["Edited", "Added", "Deleted", "Ran", "Called", "Explored", "Viewed", "Searched", "Generated", "Updated Plan"];
const BUSY_TOOLS: [&str; 4] = ["Running", "Calling", "Exploring", "Searching"];
const HINTS: [&str; 7] = ["esc", "enter", "tab", "for agents", "for shortcuts", "to interrupt", "to quit"];

#[derive(Clone, Copy, Debug)]
pub struct Pane {
    pub left: usize,
    pub width: usize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Block {
    start: usize,
    end: usize,
    bg: Color,
    width: usize,
}

/// The input box: from its top line to its bottom line.
#[derive(Clone, Copy, Debug)]
pub struct Composer {
    pub start: usize,
    /// The row with the arrow. Thumbnails of attached pictures stand above it.
    pub mark: usize,
    pub end: usize,
    pub left: usize,
    pub width: usize,
    pub focused: bool,
    pub cursor_x: usize,
}

#[derive(Clone, Copy)]
pub struct Cursor {
    pub x: usize,
    pub y: usize,
    pub visible: bool,
}

#[derive(Default)]
pub struct Painter {
    pub motion: Motion,
    /// Hides the status bar and the key hints while nothing else is going on.
    pub zen: bool,
    pub avatar: Option<&'static Avatar>,
    /// True where the companion can be a real picture.
    pub pictures: bool,
    pub wishes: Vec<Wish>,
    /// The large reactor on an empty screen and the live wave.
    pub hud: bool,
    /// How much taller than wide a cell is.
    pub shape: f64,
    /// The size it last had in the middle of a new chat.
    pub large_core: Option<(usize, usize)>,
    /// Columns and rows of the large reactor, when there is a place for it, and whether its pictures are drawn.
    pub core_size: Option<(usize, usize)>,
    pub core_ready: bool,
    /// The companion belongs to the reactor, also while a menu covers that.
    in_core: bool,
    pub facts: Vec<(&'static str, Vec<Cell>)>,
    /// The wave had to become low during this turn, and stays low until the end of it.
    pulse_low: bool,
    /// What Codex asks, when it is one sentence.
    pub question: String,
    /// The greeting, and the name of your assistant when it has one.
    pub hello: Vec<Cell>,
    pub name: Vec<Cell>,
    /// Codex needs a decision from you.
    pub needs_you: bool,
    surface: Option<Color>,
    message: Option<Color>,
    inline_code: Option<Color>,
    model: Option<String>,
    composer: Option<Composer>,
    pub asking: bool,
    /// The messages you sent that are on the screen: left, width, first and last row.
    pub messages: Vec<(usize, usize, usize, usize)>,
    /// A menu or a question is open.
    pub is_asking: bool,
    /// Codex is about to answer its own question.
    pub counting: bool,
    /// The row where the last answer starts.
    pub answer: Option<usize>,
    /// A side chat or another panel of Codex is open.
    pub is_split: bool,
    /// The tools of the newest turn that are on the screen.
    pub steps: Vec<Step>,
    /// The reactor has a place on the right side.
    pub has_sidebar: bool,
    /// Where the chats start that work, or worked last.
    works: Vec<usize>,
    /// The header of Codex is on the screen, so nothing has scrolled away yet.
    pub has_header: bool,
    /// The start of the last line of an answer that is still being written.
    pub tail: String,
    /// Where every part of the chat you write in begins, and the row where its end is.
    pub parts: Vec<(usize, Part)>,
    pub end: usize,
    /// The list that Codex has opened above the box.
    pub menu: Option<Native>,
    /// Rows above it that our own list takes.
    pub taken: usize,
}

/// Everything one frame needs.
pub struct Frame<'a> {
    pub source: &'a Grid,
    /// Where the columns that Codex knows about start and end. What is next to them is ours.
    pub left: usize,
    pub cols: usize,
    pub text: &'a [Vec<char>],
    pub theme: &'a Theme,
    pub cursor: Cursor,
    pub speaking: bool,
    /// Codex says in the title that it works.
    pub running: bool,
    /// Codex says in the title that it waits for you.
    pub needs_you: bool,
    /// The user is scrolling, so new rows are not new text.
    pub calm: bool,
}

fn letters(text: &str, style: Cell) -> impl Iterator<Item = Cell> + '_ {
    text.chars().flat_map(move |ch| {
        let width = ch.width().unwrap_or(0);
        let half = (width == 2).then(|| style.half());
        (width > 0).then(|| Cell { width: width as u8, ..style.with(ch) }).into_iter().chain(half)
    })
}

fn soft(theme: &Theme) -> Cell {
    Cell::default().fg(theme.palette.soft)
}

/// Braille, which Codex draws its logo with.
fn is_dot(cell: &Cell) -> bool {
    (0x2800..=0x28ff).contains(&cell.glyph)
}

/// Puts cells on an empty part of a row.
fn place(frame: &Frame, out: &mut Grid, pane: Pane, y: usize, x: usize, cells: &[Cell]) {
    for (i, cell) in cells.iter().enumerate() {
        out.cells[frame.at(pane, x + i, y)] = *cell;
    }
}

impl Frame<'_> {
    /// Nothing that could belong to a chat stands here yet.
    fn is_untouched(&self, pane: Pane, end: usize) -> bool {
        !(0..end).any(|y| matches!(self.row(pane, y).at(0), '•' | '◦' | '›' | '■' | '✓' | '✗' | '$'))
    }

    fn is_empty_but_dots(&self, pane: Pane, y: usize) -> bool {
        self.cells(pane, y, 0, pane.width).iter().all(|cell| cell.bg.is_none() && cell.width == 1 && (cell.is(' ') || is_dot(cell)))
    }

    fn at(&self, pane: Pane, x: usize, y: usize) -> usize {
        y * self.source.cols + pane.left + x
    }

    fn cell(&self, pane: Pane, x: usize, y: usize) -> Cell {
        self.source.cells[self.at(pane, x, y)]
    }

    fn row(&self, pane: Pane, y: usize) -> Line<'_> {
        Line(&self.text[y][pane.left..pane.left + pane.width])
    }

    fn cells(&self, pane: Pane, y: usize, from: usize, to: usize) -> &[Cell] {
        &self.source.cells[self.at(pane, from, y)..self.at(pane, to, y)]
    }

    /// Codex marks its own labels with a style a reply never has. Words alone prove nothing: a reply can contain any words.
    fn is_dim(&self, pane: Pane, y: usize, from: usize, to: usize) -> bool {
        let mut seen = self.cells(pane, y, from, to).iter().filter(|cell| !cell.is(' ') && cell.width > 0).peekable();
        seen.peek().is_some() && seen.all(|cell| cell.has(DIM))
    }

    /// A side chat or an agent list splits the screen with a full-height line. Each part is painted on its own.
    fn panes(&self) -> Vec<Pane> {
        let (cols, rows) = (self.cols, self.source.rows);
        let middle = &self.text[rows / 2];
        let is_cut = |x: usize| middle[x] == '│' && self.text[rows - 1][x] == '│' && self.text.iter().filter(|line| line[x] == '│').count() as f64 >= rows as f64 * 0.8;
        let mut panes = Vec::new();
        let mut from = self.left;
        for cut in (self.left..cols).filter(|&x| is_cut(x)).chain([cols]) {
            let empty = |x: usize| (0..rows).all(|y| self.text[y][x] == ' ' && self.source.cells[y * self.source.cols + x].bg.is_none());
            // Some parts keep an empty column next to the line.
            if from > self.left && cut > from + MIN_PANE && empty(from) {
                from += 1;
            }
            if cut >= from + MIN_PANE {
                panes.push(Pane { left: from, width: cut - from });
            }
            from = cut + 1;
        }
        panes
    }

    /// Runs of rows that share one background color from the left edge.
    fn blocks(&self, pane: Pane) -> Vec<Block> {
        let mut blocks: Vec<Block> = Vec::new();
        for y in 0..self.source.rows {
            let row = self.cells(pane, y, 0, pane.width);
            let bg = row[0].bg;
            if bg.is_none() {
                continue;
            }
            let width = row.iter().take_while(|cell| cell.bg == bg).count();
            if width < MIN_PANE {
                continue;
            }
            match blocks.last_mut() {
                Some(last) if last.end + 1 == y && last.bg == bg && last.width == width => last.end = y,
                _ => blocks.push(Block { start: y, end: y, bg, width }),
            }
        }
        blocks
    }

    fn is_prompt(&self, pane: Pane, block: &Block) -> bool {
        self.mark(pane, block).is_some()
    }

    /// The row with the arrow in an input box or a sent message. Only attached pictures can stand above it, and those rows
    /// have nothing in their margin.
    fn mark(&self, pane: Pane, block: &Block) -> Option<usize> {
        // Faint stars can be anywhere in an empty box. They have another color than the text.
        let is_mark = |cell: &Cell| cell.is('›') || cell.is('!');
        let ink = (block.start + 1..block.end).map(|y| self.cell(pane, 0, y)).find(is_mark)?.fg;
        let blank = |y: usize, to: usize| self.cells(pane, y, 0, to).iter().all(|cell| cell.is(' ') || cell.is_star(ink));
        let y = (block.start + 1..block.end).find(|&y| !blank(y, INPUT_COLUMN))?;
        let arrow = is_mark(&self.cell(pane, 0, y)) && (self.cell(pane, 1, y).is(' ') || self.cell(pane, 1, y).is_star(ink));
        (arrow && blank(block.start, block.width) && blank(block.end, block.width)).then_some(y)
    }

    /// Command output is printed as it is. Everything between a command line and its result line is off limits.
    fn output(&self, pane: Pane, end: usize) -> Vec<bool> {
        let mut masked = vec![false; end];
        let is_command = |line: Line, y| line.starts("$ ") && !self.cell(pane, 0, y).fg.is_none();
        let mut inside = false;
        for y in (0..end).rev() {
            let line = self.row(pane, y);
            if (line.starts("✓ ") || line.starts("✗ ")) && self.cell(pane, 0, y).has(BOLD) {
                inside = true;
            } else if is_command(line, y) || (inside && line.at(0) == '›' && !self.cell(pane, 0, y).bg.is_none()) {
                inside = false;
            } else {
                masked[y] = inside;
            }
        }
        let mut open = false;
        for (y, hidden) in masked.iter_mut().enumerate() {
            let line = self.row(pane, y);
            if is_command(line, y) {
                open = true;
            } else if matches!(line.at(0), '•' | '◦' | '▸' | '▾' | '›' | '✓' | '✗' | '✻' | '■' | '✔') {
                open = false;
            } else if open {
                *hidden = true;
            }
        }
        masked
    }

    /// Finds where the label ends and the time starts on the line that shows Codex is busy.
    /// Its time is dim. In a reply nothing after the bullet is, and in a thought the bullet is dim too.
    fn working(&self, pane: Pane, y: usize) -> Option<usize> {
        let line = self.row(pane, y);
        if !matches!(line.at(0), '•' | '◦') || line.at(1) != ' ' || self.cell(pane, 0, y).has(DIM) {
            return None;
        }
        (3..line.end()).rev().find(|&x| {
            line.at(x) == '(' && line.at(x - 1) == ' ' && {
                let time = duration(line.from(x + 1));
                let rest = line.from(x + 1 + time);
                time > 0 && (rest.at(0) == ')' || (rest.starts(" • ") && (rest.has("interrupt)") || line.at(line.end() - 1) == '…'))) && self.is_dim(pane, y, x, x + 3)
            }
        })
    }

    /// `>_ OpenAI Codex (v1.2.3)` with its folder below it. Returns the version.
    fn header(&self, pane: Pane, y: usize) -> Option<String> {
        let line = self.row(pane, y);
        let x = line.spaces();
        let rest = line.from(x).after(">_ OpenAI Codex")?;
        if x > 3 || y + 2 >= self.source.rows || !self.row(pane, y + 2).is_blank() {
            return None;
        }
        let version = rest.trimmed();
        let version = if version.is_empty() { String::new() } else { version.strip_prefix('(')?.strip_suffix(')')?.to_string() };
        let ours = !self.cell(pane, x, y).fg.is_none() && self.cell(pane, x + 3, y).has(BOLD) && self.is_dim(pane, y + 1, 0, pane.width);
        ours.then_some(version)
    }
}

/// `• Edited readme.md (+1 -1)` split into its parts, as columns.
struct Edit {
    verb: &'static str,
    name: (usize, usize),
    added: (usize, usize),
    removed: (usize, usize),
}

fn edit(frame: &Frame, pane: Pane, y: usize) -> Option<Edit> {
    let line = frame.row(pane, y);
    let verb = ["Edited", "Added", "Deleted"].into_iter().find(|verb| line.from(2).starts(verb) && line.at(2 + verb.len()) == ' ')?;
    let close = line.end().checked_sub(1).filter(|&x| line.at(x) == ')')?;
    let minus = (0..close).rev().find(|&x| line.at(x) == '-')?;
    let plus = (0..minus).rev().find(|&x| line.at(x) == '+')?;
    let start = 3 + verb.len();
    let counted = line.from(minus + 1).digits() == close - minus - 1 && close > minus + 1;
    let paired = line.from(plus + 1).digits() + plus + 2 == minus && minus > plus + 2 && line.at(minus - 1) == ' ';
    let opened = plus > start + 2 && line.at(plus - 1) == '(' && line.at(plus - 2) == ' ';
    // The two counts are green and red from the palette. A reply cannot print those.
    let colored = frame.cell(pane, plus, y).fg == GREEN && frame.cell(pane, minus, y).fg == RED;
    (counted && paired && opened && colored).then_some(Edit { verb, name: (start, plus - 2), added: (plus, minus - 1), removed: (minus, close) })
}

impl Painter {
    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    pub fn paint(&mut self, frame: &Frame, out: &mut Grid, now: i64) -> Option<Composer> {
        self.motion.tick(now);
        self.composer = None;
        self.asking = false;
        (self.is_asking, self.counting) = (false, false);
        self.messages.clear();
        self.wishes.clear();
        self.needs_you = false;
        self.core_size = None;
        self.tail.clear();
        self.steps.clear();
        self.parts.clear();
        self.end = 0;
        self.menu = None;
        self.has_header = false;
        self.in_core = false;
        self.question.clear();
        let panes = frame.panes();
        self.is_split = panes.len() > 1;
        let works: Vec<usize> = panes.into_iter().filter(|&pane| self.pane(frame, out, pane)).map(|pane| pane.left).collect();
        let mut working = !works.is_empty();
        if working {
            self.works = works;
        }
        // Its working line goes when the answer starts to arrive. The turn is over when the title says so too.
        working |= frame.running && self.motion.is_busy();
        self.motion.work(self.composer.is_some().then_some(working));
        // A menu you opened yourself is not a question to you.
        self.needs_you &= self.motion.is_busy();
        self.motion.move_companion(self.in_core, self.messages.is_empty());
        self.pulse_low &= self.motion.pulse().is_some();
        for wish in &mut self.wishes {
            if let Look::Companion(pose) = &mut wish.look {
                *pose = self.motion.pose(self.needs_you);
            }
        }
        if !self.asking {
            self.motion.reveal("");
        }
        self.composer
    }

    fn pane(&mut self, frame: &Frame, out: &mut Grid, pane: Pane) -> bool {
        let rows = frame.source.rows;
        let blocks = frame.blocks(pane);
        let composer = self.find_composer(frame, pane, &blocks);
        let view = if composer.is_some() { None } else { self.find_view(frame, pane) };
        let end = composer.map(|block| block.start).or(view.map(|view| view.0)).unwrap_or(rows);
        selections(frame, out, pane);
        if pane.left > frame.left {
            tab(frame, out, pane);
        }
        let messages: Vec<&Block> = blocks.iter().filter(|block| Some(**block) != composer && (Some(block.bg) == self.message || frame.theme.is_sent(block.bg))).collect();
        for (i, block) in messages.iter().enumerate() {
            self.messages.push((pane.left, block.width, block.start, block.end));
            sent(frame, out, pane, block, if i + 1 == messages.len() { self.motion.sent() } else { 1.0 });
        }
        if let Some(block) = composer {
            here(frame, out, pane, block.start);
        }
        let menu = composer.and_then(|block| menu(frame, pane, block.start));
        let end = menu.unwrap_or(end);
        let core = composer.filter(|_| self.messages.is_empty() && self.core_size.is_none()).and_then(|_| self.core_place(frame, pane, end.saturating_sub(self.taken)));
        self.core_size = self.core_size.or(core.map(|(_, _, cols, rows)| (cols, rows)));
        self.large_core = self.core_size.or(self.large_core);
        self.in_core |= (self.has_sidebar && !self.messages.is_empty()) || core.is_some() || (menu.is_some() && self.motion.is_in_core());
        if pane.left == frame.left {
            self.end = end;
        }
        if let (Some(top), Some(block)) = (menu, composer) {
            let chosen = (top..block.start).find(|&y| frame.row(pane, y).at(0) == '›');
            self.menu = chosen.map(|chosen| Native { top, chosen, name: frame.row(pane, chosen).from(INPUT_COLUMN).text().split(' ').next().unwrap_or_default().into() });
        }
        let working = self.chat(frame, out, pane, end, composer.is_some());
        if let Some(place) = core {
            self.core(frame, out, pane, place, end);
        }
        if let Some(block) = composer {
            self.input(frame, out, pane, &block, menu.is_some());
            for y in end..block.start {
                sheet(frame, out, pane, y, block.width);
            }
        }
        if let Some((start, end)) = view {
            self.question(frame, out, pane, start, end);
        }
        if let Some(end) = composer.map(|block| block.end).or(view.map(|view| view.1)) {
            self.footer(frame, out, pane, end + 1);
        }
        working
    }

    fn find_composer(&mut self, frame: &Frame, pane: Pane, blocks: &[Block]) -> Option<Block> {
        let prompts: Vec<&Block> = blocks.iter().filter(|block| frame.is_prompt(pane, block)).collect();
        let known = frame.theme.background.is_some();
        let mut composer = None;
        if let Some(last) = blocks.last()
            && prompts.last() == Some(&last)
            && frame.source.rows - 1 - last.end <= MAX_FOOTER_ROWS
        {
            let Cursor { x, y, visible } = frame.cursor;
            let focused = visible && y > last.start && y < last.end && x >= pane.left && x < pane.left + last.width;
            if focused {
                self.surface = Some(last.bg);
                self.motion.follow(x - pane.left);
            }
            if focused || Some(last.bg) == self.surface || (known && !frame.theme.is_sent(last.bg)) {
                composer = Some(*last);
                if focused || self.composer.is_none() {
                    let mark = frame.mark(pane, last).unwrap_or(last.start + 1);
                    self.composer = Some(Composer { start: last.start, mark, end: last.end, left: pane.left, width: last.width, focused, cursor_x: x });
                }
            }
        }
        for block in prompts {
            if Some(*block) != composer && Some(block.bg) != self.surface && (!known || frame.theme.is_sent(block.bg)) {
                self.message = Some(block.bg);
            }
        }
        composer
    }

    /// Menus and questions take the place of the input box.
    fn find_view(&self, frame: &Frame, pane: Pane) -> Option<(usize, usize)> {
        let rows = frame.source.rows;
        let color = |y: usize| frame.cell(pane, 0, y).bg;
        let end = (rows.saturating_sub(MAX_FOOTER_ROWS + 1)..rows).rev().find(|&y| !color(y).is_none())?;
        let inside = |y: usize| Some(color(y)) == self.surface || color(y).is_vivid();
        if !inside(end) {
            return None;
        }
        let start = (0..end).rev().take_while(|&y| inside(y)).last().unwrap_or(end);
        (end - start >= 3).then_some((start, end))
    }

    fn chat(&mut self, frame: &Frame, out: &mut Grid, pane: Pane, end: usize, live: bool) -> bool {
        let palette = &frame.theme.palette;
        let masked = frame.output(pane, end);
        let working = if live { (0..end).rev().find_map(|y| Some((y, frame.working(pane, y)?))) } else { None };
        let last = working.map_or(end, |(y, _)| y);
        if live && !frame.speaking {
            self.motion.arrive((0..last).map(|y| frame.row(pane, y).0.to_vec()).collect(), frame.calm);
        }
        self.answer = None;
        let newest = self.messages.iter().filter(|message| message.0 == pane.left).map(|message| message.3).max().unwrap_or(0);
        let mut y = 0;
        while y < end {
            let first = frame.cell(pane, 0, y);
            let row = y;
            y += 1;
            if ADDED.contains(&first.bg) || REMOVED.contains(&first.bg) {
                diff(frame, out, pane, row);
            }
            let line = frame.row(pane, row);
            if !first.bg.is_none() || masked[row] || line.is_blank() {
                continue;
            }
            let i = frame.at(pane, 0, row);
            match line.at(0) {
                _ if working.is_some_and(|(y, _)| y == row) => {
                    self.part(frame, pane, row, Part::Working);
                    self.working(frame, out, pane, row, working.unwrap().1);
                }
                '•' | '◦' => {
                    let step = self.bullet(frame, out, pane, row);
                    self.part(frame, pane, row, if step.is_some() { Part::Step } else { Part::Text });
                    if let Some((how, change)) = step.filter(|_| pane.left == frame.left && row > newest) {
                        self.steps.push(Step { how, words: words(frame, out, pane, row, INPUT_COLUMN), change });
                    }
                }
                '$' if !first.fg.is_none() => {
                    self.part(frame, pane, row, Part::Other);
                    out.cells[i].fg = palette.shell;
                }
                '✓' | '✗' => {
                    self.part(frame, pane, row, Part::Other);
                    match first.fg {
                        GREEN => out.cells[i].fg = palette.good,
                        RED => out.cells[i].fg = palette.bad,
                        _ => {}
                    }
                    // `✓ • 12ms` or `✗ (1) • 12ms`, the result of a command.
                    let code = line.from(3).digits();
                    let dot = if line.at(2) == '(' && line.from(3 + code).starts(") ") { code + 5 } else { 2 };
                    if first.has(BOLD) && line.at(dot) == '•' && frame.cell(pane, dot, row).has(DIM) {
                        out.cells[i + dot].set('·');
                    }
                }
                '■' => {
                    self.part(frame, pane, row, Part::Other);
                    restyle(frame, out, pane, row, 0, pane.width, |cell, _| {
                        if cell.fg == RED {
                            cell.fg = palette.bad;
                        }
                    });
                }
                _ if self.finished(frame, out, pane, row) => self.part(frame, pane, row, Part::Finished),
                _ if let Some((how, from)) = self.group(frame, out, pane, row, working.is_some()) => {
                    self.part(frame, pane, row, Part::Step);
                    if pane.left == frame.left && row > newest {
                        let mut words = words(frame, out, pane, row, from);
                        let verb = words.iter().position(|cell| cell.is(' ')).unwrap_or(words.len());
                        for (i, cell) in words.iter_mut().enumerate() {
                            (cell.fg, cell.at) = (Color::NONE, if i < verb { BOLD } else { 0 });
                        }
                        self.steps.push(Step { how, words, change: None });
                    }
                }
                ' ' if line.at(1) == ' ' => {
                    if line.at(2) == '└' && frame.cell(pane, 2, row).has(DIM) {
                        out.cells[i + 2].set('⎿');
                    } else if row + 2 < end
                        && let Some(version) = frame.header(pane, row)
                        && self.header(frame, out, pane, row, &version)
                    {
                        y = row + 3;
                        continue;
                    }
                    self.prose(frame, out, pane, row);
                }
                ' ' => {}
                _ => self.part(frame, pane, row, Part::Other),
            }
        }
        if live {
            let is_written = frame.running && self.motion.is_busy() && working.is_none() && self.answer.is_some();
            let last = (0..end).rev().map(|y| frame.row(pane, y).trimmed()).find(|text| !text.is_empty()).filter(|_| is_written);
            self.tail = last.unwrap_or_default().chars().take(TAIL).collect();
        }
        if live && !frame.speaking {
            self.fade_in(frame, out, pane, last);
        }
        self.track(frame, out, pane, end, working.map(|(y, _)| y));
        self.face(frame, out, pane, working.map(|(y, _)| y));
        working.is_some()
    }

    fn part(&mut self, frame: &Frame, pane: Pane, y: usize, part: Part) {
        if pane.left == frame.left {
            self.parts.push((y, part));
        }
    }

    fn fade_in(&mut self, frame: &Frame, out: &mut Grid, pane: Pane, end: usize) {
        let (Some(background), Some(foreground)) = (frame.theme.background, frame.theme.foreground) else { return };
        let mut head = None;
        for y in 0..end {
            for x in 0..pane.width {
                let age = self.motion.age(y, x);
                if age >= 1.0 {
                    continue;
                }
                let cell = &mut out.cells[frame.at(pane, x, y)];
                if age < 0.0 {
                    *cell = Cell::default().bg(cell.bg);
                    self.motion.keep(80);
                    continue;
                }
                head = if cell.is(' ') { head } else { Some((x, y)) };
                let color = if cell.fg.is_none() { foreground } else { cell.fg };
                if cell.is(' ') || cell.has(DIM) || !color.is_rgb() {
                    continue;
                }
                let behind = if cell.bg.is_rgb() { cell.bg } else { background };
                // It arrives in the light of the moment and settles into its own color.
                cell.fg = behind.mix(self.motion.shimmer(frame.theme, x).mix(color, age), 0.35 + 0.65 * age);
                if let Some(sign) = self.motion.sign(y, x, age).filter(|_| cell.width == 1 && cell.column().is_alphanumeric() && cell.link == 0) {
                    cell.set(sign);
                }
                self.motion.keep(80);
            }
        }
        // A point of light goes ahead of the words.
        let Some((x, y)) = head.filter(|&(x, _)| !self.tail.is_empty() && (INPUT_COLUMN..pane.width).contains(&(x + 1))) else { return };
        let next = frame.at(pane, x + 1, y);
        if out.cells[next].is(' ') && out.cells[next].width == 1 {
            out.cells[next] = Cell::of(BULLET).fg(self.motion.shimmer(frame.theme, x)).bg(out.cells[next].bg);
        }
    }

    /// The line that shows Codex is busy.
    fn working(&self, frame: &Frame, out: &mut Grid, pane: Pane, y: usize, time: usize) {
        let (theme, motion) = (frame.theme, &self.motion);
        let line = frame.row(pane, y);
        let end = line.end();
        let mut cells = vec![Cell::of(motion.spinner()).fg(motion.shimmer(theme, 0)), Cell::default()];
        let lit = |x: usize| motion.shimmer(theme, x);
        if line.slice(2, time).trimmed() == "Working" {
            cells.extend(motion.verb().chars().chain(['…']).enumerate().map(|(x, ch)| Cell::of(ch).fg(lit(x + 2))));
        } else {
            let name = frame.cells(pane, y, 2, time - 1);
            cells.extend(name.iter().enumerate().map(|(x, cell)| Cell { at: cell.at & ITALIC, fg: lit(x + 2), ..*cell }));
        }
        cells.push(Cell::default());
        for cell in frame.cells(pane, y, time, end) {
            let mut cell = Cell { at: 0, fg: theme.palette.soft, ..*cell };
            if cell.is('•') {
                cell.set('·');
            }
            cells.push(cell);
        }
        write(frame, out, pane, y, 0, &cells, end);
    }

    fn bullet(&mut self, frame: &Frame, out: &mut Grid, pane: Pane, y: usize) -> Option<(How, Option<String>)> {
        let palette = &frame.theme.palette;
        let source = frame.cell(pane, 0, y);
        if source.fg.is_none() && !source.has(DIM | BOLD) {
            return None;
        }
        let line = frame.row(pane, y);
        let i = frame.at(pane, 0, y);
        out.cells[i].set(BULLET);
        let label = line.from(2);
        if frame.cell(pane, 2, y).has(BOLD) {
            let below = y + 1 < frame.source.rows;
            let branch = below && {
                let next = frame.row(pane, y + 1);
                (next.starts("  └ ") || next.starts("  │ ")) && frame.cell(pane, 2, y + 1).has(DIM)
            };
            if let Some(edit) = edit(frame, pane, y) {
                edited(frame, out, pane, y, &edit);
                return Some((How::Good, Some(line.slice(edit.name.0, edit.name.1).trimmed())));
            }
            let picture = line.starts("• Viewed image ") && frame.is_dim(pane, y, 15, pane.width);
            let proven = source.fg == GREEN || source.fg == RED || branch || picture;
            if branch && label.starts("Exited (status ") {
                out.cells[i] = Cell::of(BULLET).fg(palette.bad);
                return Some((How::Bad, None));
            }
            if proven && DONE_TOOLS.iter().any(|tool| label.starts_word(tool)) {
                out.cells[i].fg = if source.fg.is_none() { palette.good } else { source.fg };
                out.cells[i].at = 0;
                let split = below && frame.row(pane, y + 1).starts("  │");
                if !split {
                    ran(frame, out, pane, y);
                }
                return Some((if source.fg == RED { How::Bad } else { How::Good }, None));
            }
            if !source.has(DIM) && BUSY_TOOLS.iter().any(|tool| label.starts_word(tool)) {
                out.cells[i].at = 0;
                out.cells[i].fg = self.motion.shimmer(frame.theme, 0);
                return Some((How::Going, None));
            }
        }
        if source.has(DIM) {
            out.cells[i].at = 0;
            // A thought is dim as a whole.
            if !frame.cell(pane, INPUT_COLUMN, y).has(DIM) {
                self.answer = Some(y);
            }
        }
        self.prose(frame, out, pane, y);
        None
    }

    /// A thin line in the empty first column ties your message, every step and the answer together. While Codex works, energy runs
    /// down along it.
    fn track(&self, frame: &Frame, out: &mut Grid, pane: Pane, end: usize, working: Option<usize>) {
        if !self.hud || self.zen {
            return;
        }
        let palette = &frame.theme.palette;
        let quiet = frame.theme.background.map_or(palette.rule, |back| back.mix(palette.rule, 0.7));
        let sent = |y: usize| self.messages.iter().any(|&(left, _, first, last)| left == pane.left && (first..=last).contains(&y));
        let newest = self.messages.iter().filter(|message| message.0 == pane.left).map(|message| message.3).max().unwrap_or(0);
        let mut from: Option<usize> = None;
        for y in 0..end {
            let mark = out.cells[frame.at(pane, 0, y)];
            let is_step = Some(y) == working || mark.is(BULLET) || mark.is('✔') || mark.is(MOON) || (self.answer == Some(y) && y >= newest);
            if sent(y) {
                from = Some(y);
            } else if is_step {
                if let Some(first) = from {
                    let free = |y: usize| [0, 1].iter().all(|&x| frame.cell(pane, x, y).is(' ') && out.cells[frame.at(pane, x, y)].is(' ') && !frame.cell(pane, x, y).has(LOCKED));
                    if (first + 1..y).all(free) {
                        for row in first + 1..y {
                            let light = if row > newest && self.is_at_work(pane) { self.motion.flow(row) } else { 0.0 };
                            let cell = &mut out.cells[frame.at(pane, 0, row)];
                            cell.set('│');
                            cell.fg = quiet.mix(frame.theme.glow(row as f64 / 40.0), light);
                        }
                    }
                }
                from = (!mark.is(MOON)).then_some(y);
            } else if !mark.is(' ') {
                from = None;
            }
        }
    }

    /// Your assistant thinks on the busy line and speaks where its answer starts, in the place of the mark there.
    fn face(&mut self, frame: &Frame, out: &mut Grid, pane: Pane, working: Option<usize>) {
        let sent = self.messages.iter().filter(|message| message.0 == pane.left).map(|message| message.3).max().unwrap_or(0);
        let Some(y) = working.or(self.answer.filter(|&y| y >= sent)) else { return };
        // It is where you are: with a side chat open, in the one you write in.
        let is_here = pane.width == frame.cols - frame.left || !frame.cursor.visible || (pane.left..pane.left + pane.width).contains(&frame.cursor.x);
        let is_one = is_here && !self.wishes.iter().any(|wish| matches!(wish.look, Look::Face(_)));
        let is_free = frame.cell(pane, 1, y).is(' ') && !frame.cells(pane, y, 0, FACE).iter().any(|cell| cell.has(LOCKED));
        if self.pictures && is_one && is_free {
            out.cells[frame.at(pane, 0, y)] = Cell::default();
            self.wishes.push(Wish { look: Look::Face(self.motion.face(self.needs_you, working.is_some())), area: (pane.left, y, FACE, 1) });
        }
    }

    /// `Worked for 4s • 1:21 PM`
    fn finished(&mut self, frame: &Frame, out: &mut Grid, pane: Pane, y: usize) -> bool {
        let line = frame.row(pane, y);
        let arrow = matches!(line.at(0), '▸' | '▾').then(|| line.at(0));
        let start = if line.at(1) == ' ' && (arrow.is_some() || line.at(0) == ' ') { 2 } else { return false };
        let Some(rest) = line.from(start).after("Worked for ") else { return false };
        let size = duration(rest);
        let clock = rest.from(size).after(" • ").map(|clock| clock.trimmed()).filter(|clock| !clock.is_empty());
        // Codex dims this row from its first column on. A thought is dim as well, but in italics and behind a plain margin.
        let ours = frame.is_dim(pane, y, 0, pane.width) && frame.cell(pane, 0, y).has(DIM) && !frame.cells(pane, y, 0, pane.width).iter().any(|cell| cell.has(ITALIC));
        if size == 0 || (clock.is_none() && !rest.from(size).is_blank()) || !ours {
            return false;
        }
        let time = rest.slice(0, size).text();
        let (verb, fresh) = self.motion.done(format!("{time} {}", clock.as_deref().unwrap_or("undefined")));
        let mut label = format!("{} {verb} for {time}", arrow.unwrap_or(MOON));
        if let Some(clock) = clock {
            label += &format!(" · {clock}");
        }
        let mut cells: Vec<Cell> = letters(&label, soft(frame.theme)).collect();
        // It takes the place of the busy line, and its light goes out slowly.
        for (x, cell) in cells.iter_mut().enumerate().filter(|_| fresh > 0.0) {
            cell.fg = cell.fg.mix(frame.theme.glow(x as f64 / 26.0), fresh);
        }
        write(frame, out, pane, y, 0, &cells, line.end());
        true
    }

    /// Several tool calls folded into one line. A click on it still opens them.
    fn group(&self, frame: &Frame, out: &mut Grid, pane: Pane, y: usize, busy: bool) -> Option<(How, usize)> {
        let line = frame.row(pane, y);
        let x = line.spaces();
        if !(2..=6).contains(&x) || !matches!(line.at(x), '▸' | '▾' | '⌕') || line.at(x + 1) != ' ' {
            return None;
        }
        // A tool can print such marks too: in its own colors, or below the └ of its call.
        let first = frame.cell(pane, x, y);
        let above = (0..y).rev().map(|y| (y, frame.row(pane, y))).find(|(_, line)| line.spaces() < 4 || line.is_blank());
        let printed = above.is_some_and(|(y, line)| line.starts("  └ ") && frame.cell(pane, 2, y).has(DIM));
        if !first.has(DIM) || !first.fg.is_none() || printed {
            return None;
        }
        let palette = &frame.theme.palette;
        let start = x + 2;
        let running = busy
            .then(|| {
                (start..line.end()).find_map(|from| {
                    let tool = BUSY_TOOLS.iter().find(|tool| line.from(from).starts_word(tool))?;
                    (from == start || line.slice(from - 3, from).starts(" · ")).then_some(from..from + tool.len())
                })
            })
            .flatten()
            .unwrap_or(0..0);
        let count = start..start + line.from(start).digits();
        restyle(frame, out, pane, y, 0, pane.width, |cell, x| {
            if !cell.has(DIM) {
                return;
            }
            cell.at &= !DIM;
            cell.fg = if running.contains(&x) { self.motion.shimmer(frame.theme, x) } else { palette.soft };
            if count.contains(&x) {
                cell.at |= BOLD;
            }
        });
        // `2 tool calls · Called echo.say` names the newest one.
        let from = if count.is_empty() { start } else { line.from(start).find(" · ").map_or(start, |at| start + at + 3) };
        let words = line.from(from).trimmed();
        let code = words.rsplit_once("(exit ").and_then(|(_, code)| code.strip_suffix(')'));
        let how = match () {
            _ if words.split(' ').next().is_some_and(|verb| verb.ends_with("ing")) => How::Going,
            _ if code.is_some_and(|code| code != "0") => How::Bad,
            _ => How::Good,
        };
        Some((how, from))
    }

    /// Calm text colors: bold is bold, italic is italic, code has one color. Code blocks keep their own colors.
    fn prose(&mut self, frame: &Frame, out: &mut Grid, pane: Pane, y: usize) {
        let palette = &frame.theme.palette;
        let line = frame.row(pane, y);
        let row = frame.cells(pane, y, 0, pane.width);
        let mut plain = false;
        let mut colors: Vec<Color> = Vec::new();
        for cell in row[2..].iter().filter(|cell| !cell.is(' ') && cell.bg.is_none()) {
            let ch = cell.column();
            if cell.fg.is_none() {
                plain = true;
            } else if cell.fg.is_rgb() && !cell.has(BOLD | ITALIC | UNDERLINE) && (ch.is_ascii_alphanumeric() || "_./-".contains(ch)) && !colors.contains(&cell.fg) {
                colors.push(cell.fg);
            }
        }
        let hashes = line.0.iter().skip(2).take_while(|ch| **ch == '#').count();
        // Every heading is bold or italic. A comment in a code block is not.
        let heading = line.at(1) == ' ' && (1..=6).contains(&hashes) && line.at(2 + hashes) == ' ' && row[2].has(BOLD | ITALIC);
        let indent = line.spaces();
        // A quote has its color from the first column on. Code does not.
        let quote = indent >= 2 && line.at(indent) == '>' && line.at(indent + 1) == ' ' && row[indent].fg.is_rgb() && row[0].fg == row[indent].fg;
        // A list mark: the columns up to and including the space after it.
        let start = 1 + line.from(1).spaces();
        let mark = start + if line.at(start) == '•' { 1 } else { line.from(start).digits() + 1 };
        let marker = start > 1 && line.at(mark) == ' ' && (line.at(start) == '•' || (mark > start + 1 && matches!(line.at(mark - 1), '.' | ')')));
        let marked = if marker { mark + 1 } else { 0 };
        if plain && colors.len() == 1 {
            self.inline_code = Some(colors[0]);
        }
        let wrapped = !plain && colors.len() == 1 && Some(colors[0]) == self.inline_code;
        // A row made only of bold or italic words, such as a table title.
        let all_marked = row[2..].iter().all(|cell| cell.is(' ') || cell.has(BOLD | ITALIC));
        if !plain && !heading && !quote && !wrapped && !all_marked {
            return;
        }
        let code = self.inline_code;
        restyle(frame, out, pane, y, 2, pane.width, |cell, x| {
            if !cell.bg.is_none() || cell.has(UNDERLINE) || cell.link != 0 {
                return;
            }
            if x < marked {
                cell.fg = Color::NONE;
            } else if !cell.fg.is_rgb() {
            } else if heading && x < 2 + hashes {
                cell.fg = palette.faint;
                cell.at = 0;
            } else if heading || quote || cell.has(BOLD | ITALIC) {
                cell.fg = Color::NONE;
            } else if Some(cell.fg) == code {
                cell.fg = palette.code;
            }
        });
        if quote {
            out.cells[frame.at(pane, indent, y)] = Cell::of('▎').fg(palette.soft);
        }
    }

    fn header(&mut self, frame: &Frame, out: &mut Grid, pane: Pane, y: usize, version: &str) -> bool {
        self.has_header = true;
        let theme = frame.theme;
        let wake = self.motion.wake();
        let codex = format!("Codex {}", version.trim_start_matches('v'));
        let model = self.model.as_ref().map_or(codex.clone(), |model| format!("{model} · {codex}"));
        let place = frame.row(pane, y + 1);
        let mut folder: Vec<Cell> = frame.cells(pane, y + 1, place.spaces(), place.end()).iter().map(|cell| Cell { at: 0, ..cell.fg(theme.palette.soft) }).collect();
        // The end of a long path says more than its start.
        let left = 1 + avatar::COLUMNS + 2;
        let room = pane.width.saturating_sub(left);
        if folder.len() > room {
            let mut from = folder.len() + 1 - room.max(1);
            while folder.get(from).is_some_and(|cell| cell.width == 0) {
                from += 1;
            }
            folder.splice(..from, [soft(theme).with('…')]);
        }
        let bold = Cell::default().at(BOLD);
        let version = concat!("Moonstone ", env!("CARGO_PKG_VERSION"));
        let title: Vec<Cell> = if self.name.is_empty() {
            letters("Moonstone", bold).chain(letters(&version[9..], soft(theme))).collect()
        } else {
            self.name.iter().map(|cell| cell.at(BOLD)).chain(letters(&format!(" · {version}"), soft(theme))).collect()
        };
        // Its head is one row above the title. When that row is taken or gone, the rest is still there.
        let head = y > 0 && frame.row(pane, y - 1).is_blank() && frame.cells(pane, y - 1, 0, pane.width).iter().all(|cell| cell.bg.is_none());
        let hello = self.hello.iter().map(|cell| cell.fg(theme.palette.menu)).collect();
        let mut texts: [Vec<Cell>; avatar::ROWS] = [hello, title, letters(&model, soft(theme)).collect(), folder];
        if wake < 1.0 {
            for (i, text) in texts.iter_mut().enumerate() {
                self.motion.lock_on(theme, text, i, wake);
            }
        }
        // There is one of it. A second header in the chat gets the one made of blocks.
        let smooth = self.pictures && !self.wishes.iter().any(|wish| matches!(wish.look, Look::Companion(_) | Look::Badge(_)));
        let art = if smooth { Default::default() } else { self.avatar.unwrap_or(&avatar::AVATARS[0]).draw(theme, &self.motion, wake) };
        let rows: Vec<Vec<Cell>> = art.iter().zip(texts).map(|(art, text)| [&[Cell::default()], &art[..], &[Cell::default(); 2], &text[..]].concat()).collect();
        let (first, rows) = if head { (y - 1, &rows[..]) } else { (y, &rows[1..]) };
        let fits = |(i, row): (usize, &Vec<Cell>)| row.len() <= pane.width && !frame.cells(pane, first + i, 0, pane.width).iter().any(|cell| cell.has(LOCKED));
        if !rows.iter().enumerate().all(fits) {
            return false;
        }
        for (i, row) in rows.iter().enumerate() {
            write(frame, out, pane, first + i, 0, row, pane.width);
        }
        if smooth {
            let look = if self.in_core { Look::Badge(0) } else { Look::Companion(Pose::default()) };
            self.wishes.push(Wish { look, area: (pane.left + 1, first, avatar::COLUMNS, rows.len()) });
        }
        true
    }

    /// A new chat has the header of Codex, no message and an empty middle, where Codex shows its logo in some windows. That is the
    /// place of the large reactor.
    fn core_place(&self, frame: &Frame, pane: Pane, end: usize) -> Option<(usize, usize, usize, usize)> {
        let all = frame.source.rows;
        let rows = all.saturating_sub(CORE_KEEPS).min(CORE_ROWS) & !1;
        let cols = (rows as f64 * self.shape).round() as usize & !1;
        if !self.pictures || !self.hud || self.zen || rows < CORE_LEAST || pane.width < cols + 4 {
            return None;
        }
        let y = (all - rows) / 2;
        let around = y - 1..y + rows + 1;
        // Below the header there may be a warning, a tip or the servers that start. It only needs its place in the middle.
        let is_new = || (0..around.start).any(|y| frame.header(pane, y).is_some());
        // Dots are Codex's logo as long as nothing else is written. Later they can be a drawing of the model.
        let is_untouched = frame.is_untouched(pane, end);
        let is_empty = |y: usize| if is_untouched { frame.is_empty_but_dots(pane, y) } else { frame.row(pane, y).is_blank() && frame.is_empty_but_dots(pane, y) };
        let is_free = around.end <= end && around.clone().all(is_empty) && is_new();
        is_free.then_some((pane.left + (pane.width - cols) / 2, y, cols, rows))
    }

    fn core(&mut self, frame: &Frame, out: &mut Grid, pane: Pane, (x, y, cols, rows): (usize, usize, usize, usize), end: usize) {
        // Codex's logo goes, which is the dots in the empty rows around this place.
        let is_logo = |y: &usize| frame.is_empty_but_dots(pane, *y) && frame.is_untouched(pane, end);
        let above = (0..y).rev().take_while(is_logo);
        for y in above.chain((y..end).take_while(is_logo)) {
            for x in 0..pane.width {
                let i = frame.at(pane, x, y);
                if is_dot(&frame.source.cells[i]) {
                    out.cells[i] = Cell::default();
                }
            }
        }
        let Some(step) = self.motion.core(self.core_ready) else { return };
        self.wishes.push(Wish { look: Look::Core(step as u8), area: (x, y, cols, rows) });
        // Two facts on each side, tied to the rings by a line.
        let palette = &frame.theme.palette;
        let start = self.motion.core_start();
        let from = x - pane.left;
        for (i, (label, value)) in self.facts.iter().enumerate() {
            let long = value.len().max(label.len());
            let row = y + if i % 2 == 0 { rows * 3 / 10 } else { rows * 7 / 10 };
            let is_left = i < 2;
            let mut line = vec![Cell::of('─').fg(palette.rule); FACT_LINE];
            line.insert(if is_left { FACT_LINE } else { 0 }, Cell::of('•').fg(palette.menu));
            let room = if is_left { from } else { pane.width - from - cols };
            if room < long + line.len() + 5 {
                continue;
            }
            let at = if is_left { from - line.len() - 1 - long - 1 } else { from + cols + 1 + line.len() + 1 };
            let line_at = if is_left { from - line.len() - 1 } else { from + cols + 1 };
            let mut words = [letters(label, Cell::default().fg(palette.soft)).collect::<Vec<_>>(), value.clone()];
            for (k, cells) in words.iter_mut().enumerate() {
                if start < 1.0 {
                    self.motion.lock_on(frame.theme, cells, i + k * 2 + 2, start);
                }
                let shift = if is_left { long - cells.len() } else { 0 };
                place(frame, out, pane, row - 1 + k, at + shift, cells);
            }
            let shown = (((start - 0.35) / 0.4).clamp(0.0, 1.0) * line.len() as f64) as usize;
            // It grows out of the ring.
            if is_left {
                let hidden = line.len() - shown;
                place(frame, out, pane, row, line_at + hidden, &line[hidden..]);
            } else {
                place(frame, out, pane, row, line_at, &line[..shown]);
            }
        }
    }

    /// The right end of the free rows above the input. Two rows when nothing is there, one when text has come that far.
    fn pulse_place(&mut self, frame: &Frame, out: &Grid, pane: Pane, block: &Block) -> Option<(usize, usize, usize, usize)> {
        self.motion.pulse().filter(|_| self.pictures && self.hud && block.width >= PULSE_NEEDS && block.start > 1)?;
        if self.wishes.iter().any(|wish| matches!(wish.look, Look::Pulse(..))) {
            return None;
        }
        let cols = if block.width >= PULSE_WIDE * 3 { PULSE_WIDE } else { PULSE };
        let x = block.width - cols - PULSE_GAP;
        let is_blank = |cell: &Cell| cell.is(' ') && cell.width == 1 && cell.bg.is_none();
        let is_free =
            |y: usize| frame.cells(pane, y, x - 1, block.width).iter().all(is_blank) && out.cells[frame.at(pane, x - 1, y)..frame.at(pane, block.width, y)].iter().all(is_blank);
        self.pulse_low |= !is_free(block.start - 2);
        let rows = if self.pulse_low { 1 } else { 2 };
        is_free(block.start - 1).then_some((pane.left + x, block.start - rows, cols, rows))
    }

    /// All light that tells of work belongs to the chat that works.
    fn is_at_work(&self, pane: Pane) -> bool {
        self.works.is_empty() || self.works.contains(&pane.left)
    }

    fn input(&mut self, frame: &Frame, out: &mut Grid, pane: Pane, block: &Block, menu: bool) {
        let palette = &frame.theme.palette;
        let row = frame.mark(pane, block).unwrap_or(block.start + 1);
        let first = frame.cell(pane, 0, row);
        let color = if first.is('!') { palette.shell } else { palette.rule };
        let pulse = if menu || (self.motion.is_going() && !self.is_at_work(pane)) { None } else { self.pulse_place(frame, out, pane, block) };
        if let (Some(area), Some((level, step))) = (pulse, self.motion.pulse()) {
            self.wishes.push(Wish { look: Look::Pulse(level, step), area });
        }
        for x in 0..block.width {
            let quiet = Cell::of('─').fg(self.motion.near_cursor(frame.theme, x as f64, color));
            out.cells[frame.at(pane, x, block.start)] = if self.is_at_work(pane) { self.motion.rule(frame.theme, x, block.width, color) } else { quiet };
            out.cells[frame.at(pane, x, block.end)] = Cell::of('─').fg(self.motion.near_cursor(frame.theme, x as f64, color));
            for y in block.start + 1..block.end {
                let cell = &mut out.cells[frame.at(pane, x, y)];
                if cell.is_star(first.fg) {
                    *cell = Cell::default();
                } else if cell.bg == block.bg {
                    cell.bg = Color::NONE;
                }
                if cell.fg == CYAN {
                    cell.fg = palette.menu;
                }
            }
        }
        let mark = &mut out.cells[frame.at(pane, 0, row)];
        if first.is('›') {
            *mark = Cell::of('❯').at(first.at & DIM);
        } else {
            mark.fg = palette.shell;
        }
    }

    /// A menu, an approval or a question from Codex. Its words and keys stay exactly as Codex wrote them.
    fn question(&mut self, frame: &Frame, out: &mut Grid, pane: Pane, start: usize, end: usize) {
        let palette = &frame.theme.palette;
        let lines: Vec<Line> = (start..=end).map(|y| frame.row(pane, y)).collect();
        for y in start..=end {
            for x in 0..pane.width {
                let cell = &mut out.cells[frame.at(pane, x, y)];
                if Some(cell.bg) == self.surface {
                    cell.bg = Color::NONE;
                }
                if ACCENT.contains(&cell.fg) {
                    cell.fg = palette.menu;
                }
            }
        }
        let width = pane.width;
        let Some(top) = lines.iter().position(|line| !line.is_blank()) else { return };
        let command = lines.iter().position(|line| line.starts("  $ "));
        // The last list that starts with 1 is the one to choose from. A command can hold a list too.
        let option = lines.iter().rposition(is_first_option);
        let title = lines[top].trimmed();
        self.is_asking = true;
        // The title can be switched off, so the usual questions are known as well. A form of a tool server says `Field 1/2`.
        let is_form = |line: &Line| line.starts("  Question ") || line.starts("  Field ");
        let asks = (top..lines.len()).find(|&y| lines[y].trimmed().ends_with('?'));
        self.question = asks.map_or(String::new(), |last| {
            let first = (top..=last).rev().take_while(|&y| !lines[y].is_blank() && !is_form(&lines[y])).last().unwrap_or(last);
            lines[first..=last].iter().map(Line::trimmed).collect::<Vec<_>>().join(" ")
        });
        self.needs_you |= frame.needs_you || title.ends_with('?') || command.is_some() || lines.iter().any(is_form);
        // Its countdown is red from the palette, which no question can print.
        self.counting |= (start..=end).any(|y| lines[y - start].find("auto-resolves in ").is_some_and(|x| frame.cell(pane, x, y).fg == RED));
        let approval = command.is_some() || title.ends_with('?');
        restyle(frame, out, pane, start + top, 0, pane.width, |cell, _| {
            if cell.has(BOLD) {
                cell.fg = palette.menu;
            }
        });
        if top > 0 {
            self.asking = true;
            let shown = self.motion.reveal(&format!("{start}{}", lines[top].text())) * width as f64;
            for x in (0..width).take_while(|&x| (x as f64) < shown) {
                let head = if shown < width as f64 { (1.0 - (shown - x as f64) / 12.0).max(0.0) } else { 0.0 };
                let color = if head > 0.0 { palette.menu.mix(frame.theme.glow(0.5), head) } else { palette.menu };
                out.cells[frame.at(pane, x, start)] = Cell::of(if approval { '─' } else { '▔' }).fg(color);
            }
        }
        if let (Some(command), Some(option)) = (command, option)
            && 0 < command
            && command < option
        {
            let gap = (command + 1..option).rev().take_while(|&y| lines[y].is_blank()).last();
            for y in [Some(command - 1), gap].into_iter().flatten().filter(|&y| y > 0 && lines[y].is_blank()) {
                for x in 0..width {
                    out.cells[frame.at(pane, x, start + y)] = Cell::of('╌').fg(palette.faint);
                }
            }
        }
    }

    /// The last lines: hints get one quiet color. The status bar is ours already and stays as it is.
    fn footer(&mut self, frame: &Frame, out: &mut Grid, pane: Pane, from: usize) {
        let theme = frame.theme;
        let palette = &theme.palette;
        let rows = frame.source.rows;
        if from < rows && self.composer.is_some() {
            let line = frame.row(pane, from);
            if line.starts("  ")
                && line.at(2) != ' '
                && let Some(end) = line.from(3).find(" | ")
            {
                self.model = Some(line.slice(2, 3 + end).text());
                // The status bar uses the palette's white and yellow, which are too faint on a light background.
                if theme.light {
                    restyle(frame, out, pane, from, 0, pane.width, |cell, _| match cell.fg {
                        YELLOW => cell.fg = palette.amber,
                        WHITE => cell.fg = palette.soft,
                        _ => {}
                    });
                }
            }
        }
        if self.zen && self.composer.is_some() {
            // Only these two known lines. A warning or a question to you always stays.
            for y in from..rows {
                let line = frame.row(pane, y);
                let status = y == from && line.has(" | ") && self.model.is_some();
                if (status || line.has("for shortcuts")) && !line.has("⚠") {
                    write(frame, out, pane, y, 0, &vec![Cell::default(); pane.width], pane.width);
                }
            }
        }
        for y in from - 1..rows {
            let line = frame.row(pane, y);
            // In a question the hints are separated like the status bar is.
            let native = (line.has(" | ") && self.composer.is_some()) || line.has("reverse-i-search") || !frame.cell(pane, 0, y).bg.is_none();
            if native || !HINTS.iter().any(|hint| line.has_word(hint)) {
                continue;
            }
            restyle(frame, out, pane, y, 0, pane.width, |cell, _| {
                if cell.bg.is_none() && cell.link == 0 {
                    cell.fg = palette.soft;
                    cell.at &= !(BOLD | DIM);
                }
            });
            if let Some(plan) = line.find("Plan mode").filter(|&x| x > 3) {
                for x in plan..plan + 9 {
                    out.cells[frame.at(pane, x, y)].fg = palette.plan;
                }
                if line.slice(plan - 3, plan).is_blank() {
                    out.cells[frame.at(pane, plan - 2, y)] = Cell::of('⏸').fg(palette.plan);
                }
            }
        }
    }
}

/// The tab of a side chat: the same quiet accent as everywhere.
fn tab(frame: &Frame, out: &mut Grid, pane: Pane) {
    let palette = &frame.theme.palette;
    for x in 0..pane.width {
        let i = frame.at(pane, x, 0);
        if frame.source.cells[i].bg.is_vivid() {
            let cell = &mut out.cells[i];
            cell.bg = frame.theme.message.map_or(Color::NONE, |sheet| sheet.mix(palette.menu, CHOSEN));
            cell.fg = palette.menu;
            cell.at = (cell.at & !DIM) | BOLD;
        }
    }
}

/// The first row of the list that opens above the box for `/`, `@` and `$`. Its chosen entry has a strong color, and all of them
/// explain themselves in the same column.
fn menu(frame: &Frame, pane: Pane, end: usize) -> Option<usize> {
    let first = end.saturating_sub(MENU_ROWS);
    let is_chosen = |y: usize| frame.row(pane, y).at(0) == '›' && frame.cell(pane, 0, y).bg.is_vivid();
    let chosen = (first..end).rev().take_while(|&y| !frame.row(pane, y).is_blank()).find(|&y| is_chosen(y))?;
    let line = frame.row(pane, chosen);
    let gap = line.from(INPUT_COLUMN).find("  ")? + INPUT_COLUMN;
    let column = gap + line.from(gap).spaces();
    let is_entry = |y: usize| {
        let line = frame.row(pane, y);
        let named = line.spaces() == INPUT_COLUMN && line.slice(column - 2, column).is_blank();
        (named || line.spaces() == column) && line.at(column) != ' ' && frame.cell(pane, column, y).has(DIM)
    };
    let top = (first..=chosen).rev().take_while(|&y| y == chosen || is_entry(y)).last()?;
    // The one for `@` has a title and tabs above it.
    let is_title = |y: usize| frame.row(pane, y).trimmed() == "Mentions" && frame.cell(pane, INPUT_COLUMN, y).has(BOLD);
    Some((top.saturating_sub(MENU_TITLE)..top).find(|&y| is_title(y)).unwrap_or(top))
}

/// The list lies on its own sheet, so it never runs into the text above it.
fn sheet(frame: &Frame, out: &mut Grid, pane: Pane, y: usize, width: usize) {
    let Some(sheet) = frame.theme.message else { return };
    let chosen = frame.cell(pane, 0, y).bg.is_vivid();
    for x in 0..width {
        let cell = &mut out.cells[frame.at(pane, x, y)];
        if !cell.bg.is_rgb() {
            cell.bg = if chosen { sheet.mix(frame.theme.palette.menu, CHOSEN) } else { sheet };
        }
    }
}

/// Writes cells from left to right. Changes nothing and returns false when they do not fit or something there must stay.
fn write(frame: &Frame, out: &mut Grid, pane: Pane, y: usize, x: usize, cells: &[Cell], clear_to: usize) -> bool {
    let end = x + cells.len();
    let last = end.max(clear_to.min(pane.width));
    if end > pane.width || frame.cells(pane, y, x, last).iter().any(|cell| cell.has(LOCKED)) {
        return false;
    }
    let first = frame.at(pane, x, y);
    out.cells[first..first + cells.len()].copy_from_slice(cells);
    out.cells[first + cells.len()..first + last - x].fill(Cell::default());
    true
}

fn restyle(frame: &Frame, out: &mut Grid, pane: Pane, y: usize, from: usize, to: usize, mut change: impl FnMut(&mut Cell, usize)) {
    for x in from..to {
        let cell = &mut out.cells[frame.at(pane, x, y)];
        if !cell.is(' ') || cell.has(INVERSE) {
            change(cell, x);
        }
    }
}

/// The chosen row of any list: Codex fills it with a strong color, here it is a pointer and colored text.
fn selections(frame: &Frame, out: &mut Grid, pane: Pane) {
    let Grid { cols, rows, ref cells } = *frame.source;
    let bg = |i: usize| cells.get(i).map(|cell| cell.bg);
    for y in 0..rows {
        let line = frame.row(pane, y);
        for x in (0..8.min(pane.width)).filter(|&x| line.at(x) == '›') {
            let first = frame.at(pane, x, y);
            let fill = cells[first].bg;
            if !fill.is_vivid() || (x > 0 && cells[first - 1].bg == fill) {
                continue;
            }
            let size = frame.cells(pane, y, x, pane.width).iter().take_while(|cell| cell.bg == fill).count();
            if size < 10 {
                continue;
            }
            // One entry can be more than one row tall.
            let more = |row: usize| {
                let i = first + row * cols;
                bg(i) == Some(fill) && bg(i + size - 1) == Some(fill) && !cells[i].is('›')
            };
            let tall = 1 + (1..rows).take_while(|&row| more(row)).count();
            // The row takes the background around it. The input box right below a menu does not count.
            let around: Vec<Color> = [bg(first + tall * cols), first.checked_sub(cols).and_then(bg)].into_iter().flatten().filter(|color| !color.is_vivid()).collect();
            let behind = if around.contains(&Color::NONE) { Color::NONE } else { around.first().copied().unwrap_or_default() };
            for row in 0..tall {
                // What it is called stands out, what it does stays light.
                let name = Line(&line.0[x..]).from(2).find("  ").map_or(size, |gap| gap + 2);
                for (i, cell) in out.cells[first + row * cols..first + row * cols + size].iter_mut().enumerate() {
                    cell.bg = behind;
                    cell.fg = frame.theme.palette.menu;
                    cell.at &= !(BOLD | DIM);
                    cell.at |= if row == 0 && i < name { BOLD } else { 0 };
                }
            }
            out.cells[first].set('❯');
            break;
        }
    }
}

/// A message you sent: one soft bar instead of a tall box.
/// `  Local  ⌃x b cycle`: with Codex Cloud connected, a new chat says that it runs on this computer. That is what everybody expects.
fn here(frame: &Frame, out: &mut Grid, pane: Pane, end: usize) {
    for y in end.saturating_sub(2)..end {
        let line = frame.row(pane, y);
        let size = line.trimmed().chars().count() + 2;
        if line.starts("  Local  ") && line.trimmed().ends_with(" cycle") && size < 30 && frame.is_dim(pane, y, size - 5, size) {
            let from = frame.at(pane, 0, y);
            out.cells[from..from + size].fill(Cell::default());
        }
    }
}

/// What stands in this row from this column on, in our colors.
fn words(frame: &Frame, out: &Grid, pane: Pane, y: usize, from: usize) -> Vec<Cell> {
    let at = frame.at(pane, from, y);
    let cells = &out.cells[at..at + pane.width - from];
    let size = cells.iter().rposition(|cell| !cell.is(' ')).map_or(0, |x| x + 1);
    cells[..size].to_vec()
}

fn sent(frame: &Frame, out: &mut Grid, pane: Pane, block: &Block, shown: f64) {
    let head = (shown * (block.width + 10) as f64) as usize;
    for y in block.start..=block.end {
        let edge = (y == block.start || y == block.end) && frame.row(pane, y).slice(0, block.width).is_blank();
        let bar = if edge { Color::NONE } else { frame.theme.message.unwrap_or(block.bg) };
        for x in 0..block.width {
            let cell = &mut out.cells[frame.at(pane, x, y)];
            if cell.bg == block.bg {
                // It rolls out from the left with a soft edge.
                cell.bg = match head.saturating_sub(x) {
                    _ if shown >= 1.0 || bar.is_none() => bar,
                    0 => Color::NONE,
                    near => bar.mix(frame.theme.glow(0.4), (0.5 - near as f64 / 20.0).max(0.0)),
                };
            }
        }
        let first = &mut out.cells[frame.at(pane, 0, y)];
        if first.is('›') {
            *first = soft(frame.theme).bg(first.bg);
            first.set('❯');
        }
    }
}

/// `Edited readme.md (+1 -1)` becomes `Update(readme.md) +1 -1`.
fn edited(frame: &Frame, out: &mut Grid, pane: Pane, y: usize, edit: &Edit) {
    let palette = &frame.theme.palette;
    let line = frame.row(pane, y);
    let name = line.slice(edit.name.0, edit.name.1);
    let many = name.digits() > 0 && matches!(name.from(name.digits()).text().as_str(), " file" | " files");
    let verb = match edit.verb {
        "Edited" => "Update",
        "Added" => "Write",
        _ => "Delete",
    };
    let plain = Cell::default();
    let mut cells = vec![Cell::of(BULLET).fg(palette.good), plain];
    cells.extend(letters(verb, plain.at(BOLD)));
    cells.push(Cell::of(if many { ' ' } else { '(' }));
    cells.extend_from_slice(frame.cells(pane, y, edit.name.0, edit.name.1));
    if !many {
        cells.push(Cell::of(')'));
    }
    for ((from, to), color) in [(edit.added, palette.plus), (edit.removed, palette.minus)] {
        let count = line.slice(from, to).text();
        cells.push(plain);
        cells.extend(letters(&count, plain.fg(if &count[1..] == "0" { palette.soft } else { color })));
    }
    write(frame, out, pane, y, 0, &cells, line.end());
}

/// `Ran ls` becomes `Bash(ls)`, when the whole command is on this line.
fn ran(frame: &Frame, out: &mut Grid, pane: Pane, y: usize) {
    let line = frame.row(pane, y);
    let Some((from, to)) = [("Ran ", "Bash"), ("Viewed image ", "Read")].into_iter().find(|(from, _)| line.from(2).starts(from)) else { return };
    let start = 2 + from.len();
    if line.at(start) == ' ' {
        return;
    }
    let mut cells = vec![out.cells[frame.at(pane, 0, y)], Cell::default()];
    cells.extend(letters(to, Cell::default().at(BOLD)));
    cells.push(Cell::of('('));
    cells.extend_from_slice(frame.cells(pane, y, start, line.end()));
    cells.push(Cell::of(')'));
    write(frame, out, pane, y, 0, &cells, line.end());
}

fn diff(frame: &Frame, out: &mut Grid, pane: Pane, y: usize) {
    let palette = &frame.theme.palette;
    let added = ADDED.contains(&frame.cell(pane, 0, y).bg);
    let (fill, ink, native) = if added { (palette.added, palette.plus, ADDED) } else { (palette.removed, palette.minus, REMOVED) };
    // The line number and its + or -.
    let line = frame.row(pane, y);
    let mut sign = line.spaces();
    sign += line.from(sign).digits();
    if line.at(sign) == ' ' {
        sign += 1;
    }
    let gutter = if matches!(line.at(sign), '+' | '-') { sign + 1 } else { 0 };
    for x in 0..pane.width {
        let cell = &mut out.cells[frame.at(pane, x, y)];
        if !fill.is_none() && native.contains(&cell.bg) {
            cell.bg = fill;
        }
        if x < gutter && !cell.is(' ') && (!frame.theme.light || !fill.is_none()) {
            cell.fg = ink;
            cell.at &= !DIM;
        }
    }
}

fn is_first_option(line: &Line) -> bool {
    let mut x = line.spaces();
    if x > 4 {
        return false;
    }
    if matches!(line.at(x), '›' | '❯') {
        x += 1;
        x += line.from(x).spaces().min(2);
    }
    line.from(x).starts("1. ")
}
