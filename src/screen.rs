//! A small terminal emulator. It follows what Codex draws so the painter knows what is on screen.
//! It only has to understand what a full-screen Rust app sends; everything else passes by untouched.

use std::collections::HashMap;

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::color::Color;
use crate::grid::*;

#[derive(Clone, Copy, PartialEq)]
enum State {
    Ground,
    Escape,
    EscapeSkip,
    Csi,
    Osc,
    /// Pictures and other long strings that end with ESC \.
    Text,
}

#[derive(Clone, Copy, Default)]
struct Pen {
    x: usize,
    y: usize,
    wrap: bool,
    cell: Cell,
}

#[derive(Default)]
struct Links {
    list: Vec<(String, String)>,
    known: HashMap<(String, String), u16>,
}

#[derive(Default)]
struct Glyphs {
    list: Vec<String>,
    known: HashMap<String, u32>,
}

impl Glyphs {
    fn id(&mut self, text: &str) -> u32 {
        if let Some(&id) = self.known.get(text) {
            return id;
        }
        let id = LONG + self.list.len() as u32;
        self.known.insert(text.into(), id);
        self.list.push(text.into());
        id
    }
}

/// Bytes of one character with everything that belongs to it.
const MOST_MARKS: usize = 128;
/// Some terminals, and some fonts, draw these over two columns.
const ROUND: [char; 7] = ['•', '●', '○', '◔', '◑', '◕', '☾'];

/// How many columns Codex gives a character. This is `display_width` in its width.rs.
fn columns(text: &str) -> usize {
    text.width() + text.chars().filter(|ch| matches!(ch, '\u{ff9e}' | '\u{ff9f}')).count()
}

/// A picture Codex has placed on the screen, in cells.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placed {
    pub x: usize,
    pub y: usize,
    pub cols: usize,
    pub rows: usize,
    /// Tells pictures apart without keeping them.
    pub hash: u64,
}

impl Placed {
    pub fn covers(&self, x: usize, y: usize) -> bool {
        (self.x..self.x + self.cols).contains(&x) && (self.y..self.y + self.rows).contains(&y)
    }

    pub fn meets(&self, (x, y, cols, rows): (usize, usize, usize, usize)) -> bool {
        self.x < x + cols && x < self.x + self.cols && self.y < y + rows && y < self.y + self.rows
    }
}

/// Larger pictures are not kept.
const MOST: usize = 6 << 20;
const HASH: u64 = 0xcbf2_9ce4_8422_2325;

/// The picture command that is coming in right now.
#[derive(Default)]
struct Graphics {
    active: bool,
    payload: bool,
    head: Vec<u8>,
    hash: u64,
    raw: Vec<u8>,
    /// A picture that arrives in pieces: its number, place and size.
    open: Option<(u32, Placed)>,
}

pub struct Screen {
    pub grid: Grid,
    /// Cells Codex has written since the last look at the screen.
    pub written: Vec<bool>,
    pub alternate: bool,
    pub cursor_visible: bool,
    pub in_frame: bool,
    /// True between "save cursor" and "restore cursor". Codex does that around pictures.
    pub cursor_saved: bool,
    /// Codex gives the screen away, for example to an editor opened with Ctrl+G.
    pub away: bool,
    /// The title of the window has a spinner as long as Codex works on something.
    pub running: bool,
    /// It has had one before, so the title can be trusted. This part of it can be switched off in Codex.
    pub tells_running: bool,
    /// The title says that Codex waits for your decision.
    pub needs_you: bool,
    /// Codex turned its cursor on or off, so what we did to it no longer counts.
    pub cursor_changed: bool,
    /// How many answers about colors Codex is waiting for.
    pub asked: usize,
    /// True while clicks reach Codex.
    pub mouse: bool,
    pub placed: HashMap<u32, Placed>,
    /// What Codex sent for each of them, to bring one back after something covered it.
    pub commands: HashMap<u32, Vec<u8>>,
    /// Where a picture has gone away since the last look.
    pub vanished: Vec<Placed>,
    /// Pictures Codex has moved. Some terminals have lost their pixels by then.
    pub moved: Vec<u32>,
    graphics: Graphics,
    /// Rows were moved, so paint of ours may now be anywhere.
    pub stale: bool,
    /// A command that counts from the edge of the window or moves whole lines: a tab, a return, a new line.
    pub has_jumped: bool,
    /// How often Codex has asked where the cursor is and has no answer yet.
    pub places: usize,
    /// The cell of the last character, while nothing else came after it.
    last: Option<usize>,
    pen: Pen,
    saved: Pen,
    main: Option<(Grid, Pen)>,
    top: usize,
    bottom: usize,
    state: State,
    escaped: bool,
    params: Vec<u8>,
    text: Vec<u8>,
    partial: Vec<u8>,
    links: Links,
    glyphs: Glyphs,
}

impl Screen {
    pub fn new(cols: usize, rows: usize) -> Self {
        Screen {
            grid: Grid::new(cols, rows),
            written: vec![true; cols * rows],
            alternate: false,
            cursor_visible: true,
            in_frame: false,
            cursor_saved: false,
            away: false,
            running: false,
            tells_running: false,
            needs_you: false,
            cursor_changed: false,
            asked: 0,
            mouse: false,
            placed: HashMap::new(),
            commands: HashMap::new(),
            vanished: Vec::new(),
            moved: Vec::new(),
            graphics: Graphics { hash: HASH, ..Graphics::default() },
            stale: false,
            has_jumped: false,
            places: 0,
            last: None,
            pen: Pen::default(),
            saved: Pen::default(),
            main: None,
            top: 0,
            bottom: rows - 1,
            state: State::Ground,
            escaped: false,
            params: Vec::new(),
            text: Vec::new(),
            partial: Vec::new(),
            links: Links::default(),
            glyphs: Glyphs::default(),
        }
    }

    pub fn cursor(&self) -> (usize, usize) {
        (self.pen.x, self.pen.y)
    }

    /// False in the middle of a sequence, a picture or a word. Nothing may be written to the terminal then.
    pub fn at_rest(&self) -> bool {
        self.state == State::Ground && self.partial.is_empty() && self.last.is_none()
    }

    pub fn link(&self, id: u16) -> Option<&(String, String)> {
        self.links.list.get((id as usize).checked_sub(1)?)
    }

    pub fn glyph(&self, glyph: u32) -> Option<&str> {
        self.glyphs.list.get(glyph.checked_sub(LONG)? as usize).map(String::as_str)
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let mut grid = Grid::new(cols, rows);
        for y in 0..rows.min(self.grid.rows) {
            for x in 0..cols.min(self.grid.cols) {
                grid.cells[y * cols + x] = self.grid.cells[y * self.grid.cols + x];
            }
        }
        self.grid = grid;
        // Every remembered cursor position has to fit the new window too.
        let fit = |pen: &mut Pen| (pen.x, pen.y, pen.wrap) = (pen.x.min(cols - 1), pen.y.min(rows - 1), false);
        if let Some((main, pen)) = &mut self.main {
            *main = Grid::new(cols, rows);
            fit(pen);
        }
        fit(&mut self.pen);
        fit(&mut self.saved);
        self.written = vec![true; cols * rows];
        self.last = None;
        (self.top, self.bottom) = (0, rows - 1);
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.step(byte);
        }
    }

    fn step(&mut self, byte: u8) {
        match self.state {
            State::Ground => self.ground(byte),
            State::Escape => self.escape(byte),
            State::EscapeSkip => self.state = State::Ground,
            State::Csi => match byte {
                0x40..=0x7e => {
                    self.state = State::Ground;
                    self.csi(byte);
                }
                0x1b => self.state = State::Escape,
                0x18 | 0x1a => self.state = State::Ground,
                0x20..=0x3f => self.params.push(byte),
                _ => self.control(byte),
            },
            State::Osc | State::Text => {
                let osc = self.state == State::Osc;
                if self.escaped {
                    self.escaped = false;
                    self.state = State::Ground;
                    if osc {
                        self.osc();
                    } else if self.graphics.active {
                        self.graphic();
                    }
                    if byte != b'\\' {
                        self.state = State::Escape;
                        self.escape(byte);
                    }
                } else if byte == 0x1b {
                    self.escaped = true;
                } else if osc && byte == 7 {
                    self.state = State::Ground;
                    self.osc();
                } else if byte == 0x18 || byte == 0x1a {
                    self.state = State::Ground;
                } else if osc {
                    self.text.push(byte);
                } else if self.graphics.active {
                    let Graphics { payload, head, hash, raw, .. } = &mut self.graphics;
                    if raw.len() < MOST {
                        raw.push(byte);
                    }
                    match byte {
                        _ if *payload => *hash = (*hash ^ byte as u64).wrapping_mul(0x0100_0000_01b3),
                        b';' => *payload = true,
                        _ if head.len() < 256 => head.push(byte),
                        _ => {}
                    }
                }
            }
        }
    }

    fn ground(&mut self, byte: u8) {
        if self.partial.is_empty() {
            match byte {
                0x1b => self.state = State::Escape,
                0..=0x1f | 0x7f => self.control(byte),
                0x20..=0x7e => self.print(byte as char),
                _ => self.partial.push(byte),
            }
            return;
        }
        if byte & 0xc0 != 0x80 {
            self.partial.clear();
            self.print('\u{fffd}');
            return self.ground(byte);
        }
        self.partial.push(byte);
        match std::str::from_utf8(&self.partial) {
            Ok(text) => {
                let ch = text.chars().next().unwrap();
                self.partial.clear();
                self.print(ch);
            }
            Err(error) if error.error_len().is_some() || self.partial.len() >= 4 => {
                self.partial.clear();
                self.print('\u{fffd}');
            }
            Err(_) => {}
        }
    }

    fn control(&mut self, byte: u8) {
        self.last = None;
        self.has_jumped |= matches!(byte, 9 | 13);
        match byte {
            8 => {
                self.pen.x = self.pen.x.saturating_sub(1);
                self.pen.wrap = false;
            }
            9 => self.pen.x = ((self.pen.x / 8 + 1) * 8).min(self.grid.cols - 1),
            10..=12 => self.line_feed(),
            13 => {
                self.pen.x = 0;
                self.pen.wrap = false;
            }
            _ => {}
        }
    }

    fn escape(&mut self, byte: u8) {
        self.state = State::Ground;
        self.last = None;
        self.has_jumped |= matches!(byte, b'D' | b'E' | b'M');
        match byte {
            b'[' => {
                self.params.clear();
                self.state = State::Csi;
            }
            b']' => {
                self.text.clear();
                self.escaped = false;
                self.state = State::Osc;
            }
            b'P' | b'_' | b'^' | b'X' => {
                self.graphics.active = byte == b'_';
                self.graphics.payload = false;
                self.graphics.head.clear();
                self.escaped = false;
                self.state = State::Text;
            }
            b'(' | b')' | b'*' | b'+' | b'#' | b' ' | b'%' => self.state = State::EscapeSkip,
            b'7' => {
                self.saved = self.pen;
                self.cursor_saved = true;
            }
            b'8' => {
                self.pen = self.saved;
                self.cursor_saved = false;
            }
            b'D' => self.line_feed(),
            b'E' => {
                self.pen.x = 0;
                self.line_feed();
            }
            b'M' if self.pen.y == self.top => self.scroll(self.top, -1),
            b'M' => self.pen.y = self.pen.y.saturating_sub(1),
            0x1b => self.state = State::Escape,
            _ => {}
        }
    }

    fn line_feed(&mut self) {
        self.pen.wrap = false;
        if self.pen.y == self.bottom {
            self.scroll(self.top, 1);
        } else if self.pen.y + 1 < self.grid.rows {
            self.pen.y += 1;
        }
    }

    fn blank(&self) -> Cell {
        Cell::default().bg(self.pen.cell.bg)
    }

    fn put(&mut self, i: usize, cell: Cell) {
        self.grid.cells[i] = cell;
        self.written[i] = true;
    }

    fn fill(&mut self, from: usize, to: usize) {
        let blank = self.blank();
        if from < to {
            self.split(from);
            self.split(to - 1);
        }
        for i in from..to {
            self.put(i, blank);
        }
    }

    /// Moves the lines from `from` to the bottom of the scroll region up, or down when negative.
    fn scroll(&mut self, from: usize, lines: isize) {
        let cols = self.grid.cols;
        let height = self.bottom + 1 - from;
        let by = lines.unsigned_abs().min(height);
        let (start, end) = (from * cols, (self.bottom + 1) * cols);
        if lines > 0 {
            self.grid.cells.copy_within(start + by * cols..end, start);
            self.fill(end - by * cols, end);
        } else {
            self.grid.cells.copy_within(start..end - by * cols, start + by * cols);
            self.fill(start, start + by * cols);
        }
        self.stale = true;
    }

    fn print(&mut self, ch: char) {
        let cols = self.grid.cols;
        if ch >= '\u{300}' && self.extend(ch) {
            return;
        }
        let width = columns(ch.encode_utf8(&mut [0; 4]));
        if width == 0 || width > cols {
            return;
        }
        if self.pen.wrap || self.pen.x + width > cols {
            self.pen.x = 0;
            self.line_feed();
        }
        let i = self.pen.y * cols + self.pen.x;
        self.split(i);
        self.split(i + width - 1);
        self.set(i, ch as u32, width);
        self.last = Some(i);
    }

    /// Puts a character in its cell and moves the pen behind it.
    fn set(&mut self, i: usize, glyph: u32, width: usize) {
        let cols = self.grid.cols;
        self.put(i, Cell { glyph, width: width as u8, ..self.pen.cell });
        for i in i + 1..i + width {
            self.put(i, self.pen.cell.half());
        }
        let next = i % cols + width;
        self.pen.wrap = next >= cols;
        self.pen.x = next.min(cols - 1);
    }

    /// Writing over a part of a wide character clears the rest of it. The terminal does that itself, so it keeps the color
    /// it had there, also when that color was ours. That is why this does not count as written.
    fn split(&mut self, i: usize) {
        let row = i - i % self.grid.cols;
        let first = (row..=i).rev().find(|&i| self.grid.cells[i].width > 0).unwrap_or(row);
        let cell = self.grid.cells[first];
        if cell.width != 1 {
            // A smaller window can have cut it off.
            let end = (first + (cell.width as usize).max(1)).min(row + self.grid.cols);
            self.grid.cells[first..end].fill(cell.with(' '));
        }
    }

    /// Accents, joiners and emoji variants belong to the character before them, and all of it is one cell.
    /// Codex counts the same way and moves the cursor after every such character, so it does not matter what the terminal thinks.
    fn extend(&mut self, ch: char) -> bool {
        let Some(i) = self.last else { return false };
        let Cell { glyph, width: old, .. } = self.grid.cells[i];
        // No script needs more. Thousands of accents on one letter are an attack on the memory.
        if self.glyph(glyph).is_some_and(|text| text.len() > MOST_MARKS) {
            return columns(ch.encode_utf8(&mut [0; 4])) == 0;
        }
        let mut text = self.glyph(glyph).map_or_else(|| char::from_u32(glyph).unwrap_or(' ').to_string(), str::to_string);
        text.push(ch);
        if text.graphemes(true).nth(1).is_some() {
            return false;
        }
        let width = columns(&text).clamp(1, self.grid.cols - i % self.grid.cols);
        let id = self.glyphs.id(&text);
        for i in i + old as usize..i + width {
            self.split(i);
        }
        for i in i + width..i + old as usize {
            self.put(i, self.pen.cell.with(' '));
        }
        self.set(i, id, width);
        true
    }

    /// Text as cells, one for every visible character in any script.
    pub fn cells(&mut self, text: &str) -> Vec<Cell> {
        let mut cells = Vec::new();
        for part in text.graphemes(true).filter(|part| !part.contains(char::is_control)) {
            let mut chars = part.chars();
            let glyph = match (chars.next(), chars.next()) {
                (Some(ch), None) => ch as u32,
                _ => self.glyphs.id(part),
            };
            let width = columns(part).clamp(1, 9);
            cells.push(Cell { glyph, width: width as u8, ..Cell::default() });
            cells.resize(cells.len() + width - 1, Cell::default().half());
        }
        cells
    }

    /// True for characters that a line may break at, such as Chinese and emoji.
    pub fn is_ideograph(&self, cell: Cell) -> bool {
        self.glyph(cell.glyph).map_or(char::from_u32(cell.glyph), |text| text.chars().next()).is_some_and(|ch| columns(ch.encode_utf8(&mut [0; 4])) == 2)
    }

    /// What is written in these cells.
    pub fn text(&self, cells: &[Cell]) -> String {
        let mut text = String::new();
        for cell in cells.iter().filter(|cell| cell.width > 0) {
            match self.glyph(cell.glyph) {
                Some(glyph) => text.push_str(glyph),
                None => text.push(char::from_u32(cell.glyph).unwrap_or(' ')),
            }
        }
        text
    }

    /// How many columns a terminal may use for this cell when it draws every part of a long character on its own. Terminals
    /// disagree about many marks, so each one counts unless it is an accent, a joiner or an emoji variant. Too many does no harm.
    pub fn reach(&self, cell: Cell) -> usize {
        let mark = |ch| matches!(ch, '\u{300}'..='\u{36f}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}');
        let parts = match self.glyph(cell.glyph) {
            Some(text) => text.chars().filter(|ch| !mark(*ch)).map(|ch| columns(ch.encode_utf8(&mut [0; 4])).max(1)).sum(),
            None if char::from_u32(cell.glyph).is_some_and(|ch| ROUND.contains(&ch)) => 2,
            None => 1,
        };
        parts.max(cell.width as usize)
    }

    fn csi(&mut self, last: u8) {
        self.last = None;
        let params = std::mem::take(&mut self.params);
        let prefix = params.first().copied().filter(|byte| (b'<'..=b'?').contains(byte));
        let extra = params.iter().any(|byte| (0x20..=0x2f).contains(byte));
        let body = &params[prefix.is_some() as usize..];
        match (prefix, last) {
            _ if extra => {}
            (None, b'm') => self.style(body),
            (None, _) => {
                let numbers: Vec<usize> = body.split(|&byte| byte == b';').map(number).collect();
                self.command(last, &numbers);
            }
            (Some(b'?'), b'h' | b'l') => {
                for mode in body.split(|&byte| byte == b';').map(number) {
                    self.mode(mode, last == b'h');
                }
            }
            _ => {}
        }
        self.params = params;
    }

    fn command(&mut self, last: u8, numbers: &[usize]) {
        let (cols, rows) = (self.grid.cols, self.grid.rows);
        let first = numbers.first().copied().unwrap_or(0);
        let count = first.max(1);
        let Pen { x, y, .. } = self.pen;
        let row = y * cols;
        let mut go = |x: usize, y: usize| {
            self.pen.x = x.min(cols - 1);
            self.pen.y = y.min(rows - 1);
            self.pen.wrap = false;
        };
        match last {
            b'H' | b'f' => go(numbers.get(1).copied().unwrap_or(1).max(1) - 1, count - 1),
            b'A' => go(x, y.saturating_sub(count)),
            b'B' | b'e' => go(x, y + count),
            b'C' | b'a' => go(x + count, y),
            b'D' => go(x.saturating_sub(count), y),
            b'E' => go(0, y + count),
            b'F' => go(0, y.saturating_sub(count)),
            b'G' | b'`' => go(count - 1, y),
            b'd' => go(x, count - 1),
            b'J' => match first {
                0 => self.fill(row + x, rows * cols),
                1 => self.fill(0, row + x + 1),
                2 => self.fill(0, rows * cols),
                _ => {}
            },
            b'K' => match first {
                0 => self.fill(row + x, row + cols),
                1 => self.fill(row, row + x + 1),
                _ => self.fill(row, row + cols),
            },
            b'X' => self.fill(row + x, row + (x + count).min(cols)),
            b'P' | b'@' => {
                let count = count.min(cols - x);
                if last == b'P' {
                    self.grid.cells.copy_within(row + x + count..row + cols, row + x);
                    self.fill(row + cols - count, row + cols);
                } else {
                    self.grid.cells.copy_within(row + x..row + cols - count, row + x + count);
                    self.fill(row + x, row + x + count);
                }
                self.written[row + x..row + cols].fill(true);
            }
            b'L' | b'M' if (self.top..=self.bottom).contains(&y) => {
                self.scroll(y, if last == b'M' { count as isize } else { -(count as isize) });
                self.pen.x = 0;
                self.pen.wrap = false;
            }
            b'S' => self.scroll(self.top, count as isize),
            b'T' if numbers.len() < 2 => self.scroll(self.top, -(count as isize)),
            b'r' => {
                let bottom = numbers.get(1).copied().filter(|&n| n > 0).unwrap_or(rows).min(rows);
                if count < bottom {
                    (self.top, self.bottom) = (count - 1, bottom - 1);
                    self.pen.x = 0;
                    self.pen.y = 0;
                    self.pen.wrap = false;
                }
            }
            b'n' if first == 6 => self.places += 1,
            b's' => self.saved = self.pen,
            b'u' => self.pen = self.saved,
            _ => {}
        }
    }

    /// Follows the pictures Codex puts on the screen. The protocol is the one of the kitty terminal: `Ga=T,i=7,c=6,r=3;data`.
    fn graphic(&mut self) {
        let head = std::mem::take(&mut self.graphics.head);
        let head = head.strip_prefix(b"G").unwrap_or_default();
        let value = |name: u8| head.split(|byte| *byte == b',').find_map(|part| part.strip_prefix(&[name, b'=']));
        let count = |name: u8| value(name).map_or(0, number);
        let id = value(b'i').and_then(|id| std::str::from_utf8(id).ok()?.parse().ok()).unwrap_or(0);
        let (x, y) = self.cursor();
        let here = Placed { x, y, cols: count(b'c'), rows: count(b'r'), hash: 0 };
        match value(b'a') {
            Some(b"T") => self.graphics.open = Some((id, here)),
            Some(b"p") => {
                if let Some(old) = self.placed.get(&id).copied() {
                    self.put_picture(id, Placed { hash: old.hash, ..here });
                    self.moved.push(id);
                }
            }
            Some(b"d") if value(b'd') == Some(b"I") => {
                self.vanished.extend(self.placed.remove(&id));
                self.commands.remove(&id);
            }
            _ => {}
        }
        if count(b'm') == 1 {
            // The rest follows in commands of its own.
            self.graphics.raw.extend_from_slice(b"\x1b\\\x1b_");
            return;
        }
        let raw = std::mem::take(&mut self.graphics.raw);
        if let Some((id, placed)) = self.graphics.open.take() {
            self.put_picture(id, Placed { hash: self.graphics.hash, ..placed });
            if raw.len() < MOST {
                self.commands.insert(id, [b"\x1b_", &raw[..], b"\x1b\\"].concat());
            }
        }
        self.graphics.hash = HASH;
    }

    fn put_picture(&mut self, id: u32, placed: Placed) {
        if let Some(old) = self.placed.insert(id, placed)
            && (old.x, old.y, old.cols, old.rows) != (placed.x, placed.y, placed.cols, placed.rows)
        {
            self.vanished.push(old);
        }
    }

    fn mode(&mut self, mode: usize, on: bool) {
        match mode {
            25 => {
                self.cursor_visible = on;
                self.cursor_changed = true;
            }
            2026 => self.in_frame = on,
            1000 | 1002 | 1003 => self.mouse = on,
            1049 | 1047 | 47 if on != self.alternate => {
                let (cols, rows) = (self.grid.cols, self.grid.rows);
                if on {
                    let main = std::mem::replace(&mut self.grid, Grid::new(cols, rows));
                    self.main = Some((main, self.pen));
                } else if let Some((main, pen)) = self.main.take() {
                    self.grid = main;
                    self.pen = pen;
                }
                self.alternate = on;
                self.written.fill(true);
                (self.top, self.bottom) = (0, rows - 1);
            }
            _ => {}
        }
    }

    fn style(&mut self, body: &[u8]) {
        let groups: Vec<Vec<usize>> = body.split(|&byte| byte == b';').map(|group| group.split(|&byte| byte == b':').map(number).collect()).collect();
        let cell = &mut self.pen.cell;
        let mut i = 0;
        while i < groups.len() {
            let group = &groups[i];
            i += 1;
            match group[0] {
                0 => *cell = Cell { link: cell.link, ..Cell::default() },
                1 => cell.at |= BOLD,
                2 => cell.at |= DIM,
                3 => cell.at |= ITALIC,
                4 => {
                    cell.at &= !(UNDERLINE | LOCKED);
                    match group.get(1).copied().unwrap_or(1) {
                        0 => {}
                        1 => cell.at |= UNDERLINE,
                        _ => cell.at |= UNDERLINE | LOCKED,
                    }
                }
                5 | 6 => cell.at |= BLINK,
                7 => cell.at |= INVERSE,
                8 => cell.at |= HIDDEN,
                9 => cell.at |= STRIKE,
                21 => cell.at |= UNDERLINE | LOCKED,
                22 => cell.at &= !(BOLD | DIM),
                23 => cell.at &= !ITALIC,
                24 => cell.at &= !(UNDERLINE | LOCKED),
                25 => cell.at &= !BLINK,
                27 => cell.at &= !INVERSE,
                28 => cell.at &= !HIDDEN,
                29 => cell.at &= !STRIKE,
                53 => cell.at |= OVERLINE,
                55 => cell.at &= !OVERLINE,
                code @ (30..=37 | 90..=97) => cell.fg = Color::palette((if code < 90 { code - 30 } else { code - 82 }) as u8),
                code @ (40..=47 | 100..=107) => cell.bg = Color::palette((if code < 100 { code - 40 } else { code - 92 }) as u8),
                39 => cell.fg = Color::NONE,
                49 => cell.bg = Color::NONE,
                code @ (38 | 48 | 58) => {
                    let mut parts: Vec<usize> = group[1..].to_vec();
                    if parts.is_empty() {
                        let kind = groups.get(i).map_or(0, |group| group[0]);
                        let size = if kind == 2 { 4 } else { 2 };
                        parts = groups[i..].iter().take(size).map(|group| group[0]).collect();
                        i += size;
                    } else if parts.len() > 4 {
                        parts.remove(1);
                    }
                    let color = match parts[..] {
                        [2, r, g, b, ..] => Color::rgb((r.min(255) << 16 | g.min(255) << 8 | b.min(255)) as u32),
                        [5, index, ..] => Color::palette(index.min(255) as u8),
                        _ => continue,
                    };
                    match code {
                        38 => cell.fg = color,
                        48 => cell.bg = color,
                        _ => cell.at |= LOCKED,
                    }
                }
                59 => cell.at &= !LOCKED,
                _ => {}
            }
        }
    }

    fn osc(&mut self) {
        if self.text == b"10;?" || self.text == b"11;?" {
            self.asked += 1;
        }
        let text = String::from_utf8_lossy(&std::mem::take(&mut self.text)).into_owned();
        if let Some(rest) = text.strip_prefix("8;") {
            let (params, uri) = rest.split_once(';').unwrap_or(("", ""));
            self.pen.cell.link = if uri.is_empty() { 0 } else { self.links.id(params, uri) };
        } else if let Some(state) = text.strip_prefix("7501;") {
            self.away = state.starts_with("state=clear");
        } else if let Some(title) = text.strip_prefix("0;").or_else(|| text.strip_prefix("2;")) {
            self.running = title.starts_with(|ch| matches!(ch, '\u{2800}'..='\u{28ff}'));
            self.tells_running |= self.running;
            self.needs_you = title.starts_with(['[']) && title[1..].contains("] Action Required");
        }
    }
}

impl Links {
    fn id(&mut self, params: &str, uri: &str) -> u16 {
        let key = (params.to_string(), uri.to_string());
        if let Some(&id) = self.known.get(&key) {
            return id;
        }
        if self.list.len() >= u16::MAX as usize {
            return 0;
        }
        self.list.push(key.clone());
        let id = self.list.len() as u16;
        self.known.insert(key, id);
        id
    }
}

fn number(digits: &[u8]) -> usize {
    digits.iter().filter(|byte| byte.is_ascii_digit()).fold(0usize, |sum, &byte| sum.saturating_mul(10).saturating_add((byte - b'0') as usize)).min(100_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endless_accents_stay_small() {
        let mut screen = Screen::new(20, 4);
        screen.feed(format!("a{}b", "\u{301}".repeat(200_000)).as_bytes());
        assert!(screen.text(&screen.grid.row(0)[..1]).len() <= MOST_MARKS + 2);
        assert!(screen.grid.row(0)[1].is('b'));
    }

    #[test]
    fn a_name_does_not_control_the_terminal() {
        let mut screen = Screen::new(20, 4);
        let title = screen.cells("a\x1b]0;x\x07b\r\nc");
        assert_eq!(screen.text(&title), "a]0;xbc");
    }
}
