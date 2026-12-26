//! Pictures that wait in the input box. Codex shows them as small thumbnails and nothing more. Here each one can be opened large
//! and taken out again, with the mouse.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, SystemTime};

use crate::color::{Color, Theme};
use crate::deck::step_back;
use crate::grid::*;
use crate::keys::{self, Mouse};
use crate::line::Line;
use crate::paint::{Composer, INPUT_COLUMN};
use crate::paste;
use crate::screen::{Placed, Screen};
use crate::stage::cell_of;

/// The size of Codex's thumbnails, in cells.
const TILE: (usize, usize) = (6, 3);
/// The number our own large picture has in the terminal. Codex counts from 49408.
const ID: u32 = 0x6d6f_6f6e;
const DIM_MS: f64 = 150.0;
/// Two clicks on one spot select a word in Codex, so a second one has to wait.
const REMOVE_MS: i64 = 600;
const WAITING_MS: i64 = 8000;
const LARGEST: u32 = 1800;
/// A PNG below this size goes to the terminal as it is.
const SMALL: u64 = 3 << 20;

struct Tile {
    x: usize,
    y: usize,
    file: Option<PathBuf>,
    /// Where its `[Image #1]` starts in the text.
    mark: Option<(usize, usize)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Remove(usize),
    View(usize),
    /// An `[Image #1]` in a message that was sent.
    Sent(usize),
    Shut,
    Back,
    Next,
}

struct Loaded {
    png: Vec<u8>,
    width: u32,
    height: u32,
}

/// The large picture.
struct Open {
    files: Vec<PathBuf>,
    index: usize,
    loading: Option<Receiver<Option<Loaded>>>,
    loaded: Option<Loaded>,
    /// Where the picture itself goes, set when the frame around it is drawn: column, row, columns, rows.
    area: Option<(usize, usize, usize, usize)>,
    sent: bool,
    placed: bool,
    since: i64,
}

#[derive(Default)]
pub struct Pictures {
    /// Pasted, but not on the screen yet. Without a file Codex takes it from the clipboard.
    waiting: VecDeque<(i64, Option<PathBuf>)>,
    /// What was sent with pictures: the words without spaces, and its files in the order of their numbers.
    sent: Vec<(String, Vec<PathBuf>)>,
    /// The marks of those pictures that are on the screen now: column, row, columns, message and number.
    marks: Vec<(usize, usize, usize, usize, usize)>,
    known: HashMap<u64, PathBuf>,
    tiles: Vec<Tile>,
    open: Option<Open>,
    spots: Vec<(usize, usize, usize, Spot)>,
    hover: Option<Spot>,
    removed_at: i64,
    cursor: (usize, usize),
    swallow_release: bool,
    /// The large picture has to go from the terminal.
    clear: bool,
    /// Pictures of Codex that are away while the large one covers them.
    pub hidden: Vec<u32>,
    /// Where one of ours was.
    pub left: Vec<Placed>,
    /// A panel of ours lies here.
    pub cover: Option<(usize, usize, usize, usize)>,
    /// Pixels of one cell, for the right proportions.
    pub cell: (f64, f64),
}

impl Pictures {
    pub fn pasted(&mut self, files: Vec<PathBuf>, now: i64) {
        if files.is_empty() {
            self.waiting.push_back((now, None));
        }
        self.waiting.extend(files.into_iter().map(|file| (now, Some(file))));
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The terminal may have lost the large picture.
    pub fn again(&mut self) {
        if let Some(open) = &mut self.open {
            (open.sent, open.placed) = (false, false);
        }
    }

    /// While a picture is being read or fading in, someone has to look after it.
    pub fn is_moving(&self, now: i64) -> bool {
        self.clear || self.open.as_ref().is_some_and(|open| open.loading.is_some() || (now - open.since) as f64 <= DIM_MS)
    }

    /// Mouse and keys, while they are about pictures. Returns what is left for Codex and whether something changed.
    pub fn handle(&mut self, input: &[u8], now: i64) -> (Vec<u8>, bool) {
        if self.open.is_none() && self.spots.is_empty() && !self.swallow_release {
            return (input.into(), false);
        }
        let (mut rest, mut changed) = (Vec::new(), false);
        for part in keys::parts(input) {
            let used = match keys::mouse(part) {
                Some(mouse) => self.mouse(mouse, now, &mut rest, &mut changed),
                None => self.key(part, now, &mut changed),
            };
            if !used {
                rest.extend_from_slice(part);
            }
        }
        (rest, changed)
    }

    fn mouse(&mut self, mouse: Mouse, now: i64, send: &mut Vec<u8>, changed: &mut bool) -> bool {
        let at = self.spots.iter().find(|(x, y, width, _)| mouse.y == *y && (*x..x + width).contains(&mouse.x)).map(|spot| spot.3);
        let at = at.or_else(|| {
            let inside = |tile: &Tile| (tile.x..tile.x + TILE.0).contains(&mouse.x) && (tile.y..tile.y + TILE.1).contains(&mouse.y) && tile.file.is_some();
            (self.open.is_none()).then(|| self.tiles.iter().position(inside).map(Spot::View))?
        });
        *changed |= std::mem::replace(&mut self.hover, at) != at;
        if mouse.is_left_up() && std::mem::take(&mut self.swallow_release) {
            return true;
        }
        if !mouse.is_left_down() {
            // Nothing below the large picture reacts to the mouse.
            return self.open.is_some();
        }
        if at.is_none() && self.open.is_none() {
            return false;
        }
        self.swallow_release = true;
        *changed = true;
        match at {
            Some(Spot::View(i)) => self.show(i, now),
            Some(Spot::Sent(i)) => {
                let (_, _, _, message, number) = self.marks[i];
                let files = self.sent[message].1.clone();
                self.open_at(files, number, now);
            }
            Some(Spot::Remove(i)) => self.remove(i, now, send),
            Some(Spot::Back) => self.flip(-1, now),
            Some(Spot::Next) => self.flip(1, now),
            Some(Spot::Shut) => self.shut(),
            None => {
                let on_picture =
                    self.open.as_ref().and_then(|open| open.area).is_some_and(|(x, y, cols, rows)| (x..x + cols).contains(&mouse.x) && (y..y + rows).contains(&mouse.y));
                if !on_picture {
                    self.shut();
                }
            }
        }
        true
    }

    /// Esc closes the large picture, arrows go through them and Return opens the file in the system's own viewer.
    fn key(&mut self, part: &[u8], now: i64, changed: &mut bool) -> bool {
        if self.open.is_none() || keys::is_report(part) || keys::is_release(part) {
            return false;
        }
        *changed = true;
        if keys::is_arrow(part, b'C') || keys::is_arrow(part, b'D') {
            self.flip(if part.ends_with(b"C") { 1 } else { -1 }, now);
            return true;
        }
        if part == b"\r" {
            self.launch();
        }
        self.shut();
        // Anything else is typing that goes on.
        keys::is_escape(part) || matches!(part, b"\r" | b" " | b"q")
    }

    fn show(&mut self, index: usize, now: i64) {
        // Only those that can be opened.
        let Some(wanted) = self.tiles.get(index).and_then(|tile| tile.file.clone()) else { return };
        let files: Vec<PathBuf> = self.tiles.iter().filter_map(|tile| tile.file.clone()).collect();
        let index = files.iter().position(|file| *file == wanted).unwrap_or(0);
        self.open_at(files, index, now);
    }

    fn open_at(&mut self, files: Vec<PathBuf>, index: usize, now: i64) {
        if let Some(file) = files.get(index) {
            self.open = Some(Open { loading: Some(load(file)), files, index, loaded: None, area: None, sent: false, placed: false, since: now });
        }
    }

    /// Return was pressed. The pictures in the box can still be opened from the message later.
    pub fn send(&mut self, screen: &Screen, composer: Option<Composer>) {
        let files: Option<Vec<PathBuf>> = self.tiles.iter().map(|tile| tile.file.clone()).collect();
        if let (Some(composer), Some(files)) = (composer, files.filter(|files| !files.is_empty())) {
            let text = words(screen, composer.left, composer.width, composer.mark, composer.end - 1);
            self.sent.retain(|(old, _)| *old != text);
            self.sent.push((text, files));
        }
    }

    /// Finds the marks of sent pictures in the messages on the screen, given as left, width, first and last row.
    pub fn find_sent(&mut self, screen: &Screen, messages: &[(usize, usize, usize, usize)]) {
        self.marks.clear();
        for &(left, width, first, last) in messages.iter().filter(|_| !self.sent.is_empty()) {
            let text = words(screen, left, width, first, last);
            let Some(message) = self.sent.iter().rposition(|(sent, _)| *sent == text) else { continue };
            for y in first..=last {
                let line: Vec<char> = screen.grid.row(y)[left..left + width].iter().map(Cell::column).collect();
                for x in 0..line.len() {
                    let number = Line(&line[x..]).after("[Image #").and_then(|rest| Some((rest.digits(), rest.slice(0, rest.digits()).text().parse::<usize>().ok()?)));
                    if let Some((digits, number)) = number
                        && line.get(x + 8 + digits) == Some(&']')
                        && (1..=self.sent[message].1.len()).contains(&number)
                    {
                        self.marks.push((left + x, y, 9 + digits, message, number - 1));
                    }
                }
            }
        }
    }

    /// The chat stands in other rows than Codex has it.
    pub fn move_marks(&mut self, row_of: impl Fn(usize) -> Option<usize>) {
        self.marks.retain_mut(|mark| row_of(mark.1).map(|y| mark.1 = y).is_some());
    }

    fn flip(&mut self, by: isize, now: i64) {
        let Some(open) = &self.open else { return };
        let count = open.files.len() as isize;
        if count < 2 {
            return;
        }
        let (files, since) = (open.files.clone(), open.since.min(now));
        let index = (open.index as isize + by).rem_euclid(count) as usize;
        self.leave();
        self.open = Some(Open { loading: Some(load(&files[index])), files, index, loaded: None, area: None, sent: false, placed: false, since });
    }

    pub fn shut(&mut self) {
        if self.open.is_some() {
            self.leave();
            self.hover = None;
            self.spots.clear();
        }
    }

    fn leave(&mut self) {
        let Some(open) = self.open.take() else { return };
        self.clear |= open.sent;
        self.left.extend(open.area.map(|(x, y, cols, rows)| Placed { x, y, cols, rows, hash: 0 }));
    }

    fn launch(&self) {
        // A link may lead to something that is no picture.
        let file = self.open.as_ref().and_then(|open| open.files[open.index].canonicalize().ok()).filter(|file| paste::is_picture(file));
        if let Some(file) = file {
            let program = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" };
            let run = Command::new(program).arg(file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
            if let Ok(mut child) = run {
                std::thread::spawn(move || child.wait());
            }
        }
    }

    /// Takes a picture out the way you would: click in front of its `[Image #1]` and press Delete.
    fn remove(&mut self, index: usize, now: i64, send: &mut Vec<u8>) {
        let Some((x, y)) = self.tiles.get(index).and_then(|tile| tile.mark) else { return };
        if now - self.removed_at < REMOVE_MS {
            return;
        }
        self.removed_at = now;
        let place = format!("\x1b[<0;{};{}", x + 1, y + 1);
        send.extend_from_slice(format!("{place}M{place}m\x1b[3~").as_bytes());
        // Then back to where the cursor was, which is further left now when the mark stood before it.
        let size = format!("[Image #{}]", index + 1).len();
        let (cursor_x, cursor_y) = self.cursor;
        let back = if cursor_y == y && cursor_x > x { cursor_x.saturating_sub(size).max(x) } else { cursor_x };
        if (back, cursor_y) != (x, y) {
            let place = format!("\x1b[<0;{};{}", back + 1, cursor_y + 1);
            send.extend_from_slice(format!("{place}M{place}m").as_bytes());
        }
    }

    /// Finds the thumbnails in the input box and which file each one is.
    pub fn find(&mut self, screen: &Screen, composer: Option<Composer>, now: i64) {
        self.tiles.clear();
        self.waiting.retain(|(at, _)| now - at < WAITING_MS);
        // A question from Codex takes the place of the input box, and then the large picture must not cover it.
        let Some(composer) = composer.filter(|composer| composer.focused && screen.mouse) else { return self.shut() };
        if composer.mark == composer.start + 1 {
            return;
        }
        self.cursor = screen.cursor();
        let right = composer.left + composer.width;
        let mut placed: Vec<_> = screen
            .placed
            .values()
            .filter(|placed| (placed.cols, placed.rows) == TILE && placed.y > composer.start && placed.y < composer.mark && (composer.left..right).contains(&placed.x))
            .collect();
        placed.sort_by_key(|placed| placed.x);
        // Codex paints its own marks in cyan. The same words typed by hand are not a picture.
        let mut marks = Vec::new();
        for y in composer.mark..composer.end {
            let row = &screen.grid.row(y)[composer.left..right];
            let text: String = row.iter().map(Cell::column).collect();
            marks.extend(text.match_indices("[Image #").map(|(at, _)| text[..at].chars().count()).filter(|&x| row[x].fg == Color::palette(6)).map(|x| (composer.left + x, y)));
        }
        for placed in placed {
            if !self.known.contains_key(&placed.hash) {
                while let Some((at, file)) = self.waiting.pop_front() {
                    if let Some(file) = file.or_else(|| from_clipboard(at)) {
                        self.known.insert(placed.hash, file);
                        break;
                    }
                }
            }
            let mark = marks.get(self.tiles.len()).copied();
            self.tiles.push(Tile { x: placed.x, y: placed.y, file: self.known.get(&placed.hash).filter(|file| file.is_file()).cloned(), mark });
        }
    }

    pub fn paint(&mut self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme, now: i64) {
        self.spots.clear();
        if self.open.is_some() {
            return self.paint_open(canvas, screen, theme, now);
        }
        let palette = &theme.palette;
        for (i, &(x, y, width, ..)) in self.marks.iter().enumerate() {
            for cell in &mut canvas.cells[y * canvas.cols + x..y * canvas.cols + x + width] {
                cell.fg = palette.menu;
                cell.at |= if self.hover == Some(Spot::Sent(i)) { UNDERLINE } else { 0 };
            }
            self.spots.push((x, y, width, Spot::Sent(i)));
        }
        for (i, tile) in self.tiles.iter().enumerate() {
            let mut put = |x: usize, y: usize, text: &str, spot: Spot, on: Cell, off: Cell| {
                if x + text.chars().count() > canvas.cols {
                    return;
                }
                let hot = self.hover == Some(spot);
                for (k, ch) in text.chars().enumerate() {
                    canvas.cells[y * canvas.cols + x + k] = if hot { on } else { off }.with(ch);
                }
                self.spots.push((x, y, text.chars().count(), spot));
            };
            let quiet = Cell::default().fg(palette.soft);
            if tile.mark.is_some() {
                put(tile.x + TILE.0, tile.y, "×", Spot::Remove(i), Cell::default().fg(palette.bad).at(BOLD), quiet);
            }
            if tile.file.is_some() {
                put(tile.x + 1, tile.y + TILE.1, "view", Spot::View(i), Cell::default().fg(palette.menu).at(BOLD | UNDERLINE), quiet);
            }
        }
    }

    fn paint_open(&mut self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme, now: i64) {
        let Some(open) = &mut self.open else { return };
        match open.loading.as_ref().map(Receiver::try_recv) {
            Some(Ok(Some(loaded))) => (open.loaded, open.loading) = (Some(loaded), None),
            Some(Ok(None) | Err(TryRecvError::Disconnected)) => {
                open.loading = None;
                return self.shut();
            }
            _ => {}
        }
        let Grid { cols, rows, .. } = *canvas;
        let palette = &theme.palette;
        // Everything behind steps back.
        step_back(canvas, theme, ((now - open.since) as f64 / DIM_MS).clamp(0.0, 1.0) * 0.72);
        let Some(loaded) = &open.loaded else { return };
        if cols < 30 || rows < 10 {
            return;
        }
        let (cell_width, cell_height) = cell_of(self.cell);
        let (wide, tall) = (loaded.width as f64 / cell_width, loaded.height as f64 / cell_height);
        let scale = ((cols - 6) as f64 / wide).min((rows - 6) as f64 / tall).min(1.0);
        let (picture_cols, picture_rows) = (((wide * scale).round() as usize).clamp(1, cols - 6), ((tall * scale).round() as usize).clamp(1, rows - 6));
        let name = open.files[open.index].file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let count = open.files.len();
        let hint = if count > 1 { " ← → next · enter open file · esc close " } else { " enter open file · esc close " };
        let width = (picture_cols + 4).max(hint.chars().count() + 6).max(40).min(cols);
        let height = picture_rows + 4;
        let (left, top) = ((cols - width) / 2, (rows - height) / 2);
        let line = Cell::default().fg(palette.rule);
        let quiet = Cell::default().fg(palette.soft);
        for y in 0..height {
            for x in 0..width {
                let edge = match (x, y) {
                    (0, 0) => '╭',
                    (0, y) if y == height - 1 => '╰',
                    (x, 0) if x == width - 1 => '╮',
                    (x, y) if x == width - 1 && y == height - 1 => '╯',
                    (_, y) if y == 0 || y == height - 1 => '─',
                    (x, _) if x == 0 || x == width - 1 => '│',
                    _ => ' ',
                };
                canvas.cells[(top + y) * cols + left + x] = if edge == ' ' { Cell::default() } else { line.with(edge) };
            }
        }
        let mut put = |x: usize, y: usize, cells: Vec<Cell>| {
            let start = y * cols + x;
            canvas.cells[start..start + cells.len()].copy_from_slice(&cells);
        };
        let styled = |cells: Vec<Cell>, style: Cell| -> Vec<Cell> { cells.into_iter().map(|cell| Cell { fg: style.fg, at: style.at, ..cell }).collect() };
        // From right to left: close, which one, its size. The name gets what is left.
        let hot = |spot: Spot| self.hover == Some(spot);
        let mut x = left + width - 5;
        put(x, top, styled(screen.cells(" × "), if hot(Spot::Shut) { quiet.fg(palette.bad).at(BOLD) } else { quiet }));
        self.spots.push((x, top, 3, Spot::Shut));
        if count > 1 {
            let label = format!(" ‹ {}/{count} › ", open.index + 1);
            let size = label.chars().count();
            x -= size + 1;
            put(x, top, styled(screen.cells(&label), quiet));
            for (at, spot) in [(1, Spot::Back), (size - 2, Spot::Next)] {
                if hot(spot) {
                    put(x + at, top, vec![Cell::of(if spot == Spot::Back { '‹' } else { '›' }).fg(palette.menu).at(BOLD)]);
                }
                self.spots.push((x + at - usize::from(at == 1), top, 2 + usize::from(at == 1), spot));
            }
        }
        let mut title = screen.cells(&format!(" {name} "));
        let room = x.saturating_sub(left + 3);
        if title.len() > room {
            title.truncate(room.saturating_sub(2));
            while title.last().is_some_and(|cell| cell.width != 1) {
                title.pop();
            }
            title.extend(screen.cells("… "));
        }
        if title.len() <= room {
            put(left + 2, top, styled(title, Cell::default().at(BOLD)));
        }
        let hint = screen.cells(hint);
        let hint_size = hint.len();
        put(left + 2, top + height - 1, styled(hint, quiet));
        let size = screen.cells(&format!(" {} × {} ", loaded.width, loaded.height));
        if width > size.len() + hint_size + 6 {
            put(left + width - 2 - size.len(), top + height - 1, styled(size, quiet));
        }
        let area = (left + (width - picture_cols) / 2, top + 2, picture_cols, picture_rows);
        if open.area != Some(area) {
            (open.area, open.placed) = (Some(area), false);
        }
    }

    /// Where the large picture is, so drawing over it can be noticed.
    pub fn area(&self) -> Option<(usize, usize, usize, usize)> {
        self.open.as_ref()?.area
    }

    /// The large picture with its border, or whatever else covers the chat.
    pub fn frame(&self) -> Option<(usize, usize, usize, usize)> {
        let around = |(x, y, cols, rows): (usize, usize, usize, usize)| (x.saturating_sub(2), y.saturating_sub(2), cols + 4, rows + 4);
        self.area().map(around).or(self.cover)
    }

    /// Other pictures would shine through the large one, so they leave the terminal first. It keeps their pixels.
    pub fn make_room(&mut self, screen: &Screen, out: &mut Vec<u8>) {
        if std::mem::take(&mut self.clear) {
            out.extend_from_slice(format!("\x1b_Ga=d,d=I,i={ID},q=2;\x1b\\").as_bytes());
        }
        let Some(frame) = self.frame() else { return };
        for (id, placed) in &screen.placed {
            if placed.meets(frame) && !self.hidden.contains(id) {
                out.extend_from_slice(format!("\x1b_Ga=d,d=i,i={id},q=2;\x1b\\").as_bytes());
                self.hidden.push(*id);
                self.left.push(*placed);
            }
        }
    }

    /// Puts the large picture on the terminal. `touched` means that cells below it were drawn again.
    pub fn place(&mut self, touched: bool, screen: &mut Screen, out: &mut Vec<u8>) {
        let mut again = std::mem::take(&mut screen.moved);
        if self.open.is_none() && self.cover.is_none() {
            again.append(&mut self.hidden);
        }
        // They come back to where Codex has them by now.
        for id in again.iter().filter(|id| !self.hidden.contains(id)) {
            if let (Some(placed), Some(command)) = (screen.placed.get(id), screen.commands.get(id)) {
                out.extend_from_slice(format!("\x1b7\x1b[{};{}H", placed.y + 1, placed.x + 1).as_bytes());
                out.extend_from_slice(command);
                out.extend_from_slice(b"\x1b8");
            }
        }
        let Some(open) = &mut self.open else { return };
        let (Some(loaded), Some((x, y, cols, rows))) = (&open.loaded, open.area) else { return };
        if open.placed && !touched {
            return;
        }
        out.extend_from_slice(format!("\x1b7\x1b[{};{}H", y + 1, x + 1).as_bytes());
        if open.sent {
            out.extend_from_slice(format!("\x1b_Ga=d,d=i,i={ID},q=2;\x1b\\\x1b_Ga=p,i={ID},c={cols},r={rows},C=1,q=2;\x1b\\").as_bytes());
        } else {
            let data = base64(&loaded.png);
            let mut pieces = data.as_bytes().chunks(4096).peekable();
            let mut head = format!("a=T,t=d,f=100,i={ID},c={cols},r={rows},C=1,q=2,");
            while let Some(piece) = pieces.next() {
                out.extend_from_slice(format!("\x1b_G{head}m={};", u8::from(pieces.peek().is_some())).as_bytes());
                out.extend_from_slice(piece);
                out.extend_from_slice(b"\x1b\\");
                head = "q=2,".into();
            }
        }
        out.extend_from_slice(b"\x1b8");
        (open.sent, open.placed) = (true, true);
    }
}

/// The words in some rows, without the arrow and without spaces, so a line break does not matter.
fn words(screen: &Screen, left: usize, width: usize, first: usize, last: usize) -> String {
    let rows = (first..=last).flat_map(|y| screen.grid.row(y)[left + INPUT_COLUMN.min(width)..left + width].iter());
    let cells: Vec<Cell> = rows.filter(|cell| !cell.is(' ')).copied().collect();
    screen.text(&cells)
}

/// Codex saves a picture from the clipboard next to the other temporary files.
fn from_clipboard(since: i64) -> Option<PathBuf> {
    let since = SystemTime::UNIX_EPOCH + Duration::from_millis(since.max(1000) as u64 - 1000);
    let files = fs::read_dir(std::env::temp_dir()).ok()?.flatten().filter(|entry| entry.file_name().to_string_lossy().starts_with("codex-clipboard-"));
    // On some systems this folder is shared. A file of somebody else is not your clipboard.
    let me = unsafe { libc::geteuid() };
    let own = files.filter_map(|entry| Some((entry.metadata().ok()?, entry.path()))).filter(|(about, file)| about.uid() == me && about.is_file() && paste::is_picture(file));
    own.filter_map(|(about, file)| Some((about.modified().ok()?, file))).filter(|(at, _)| *at >= since).min().map(|(_, file)| file)
}

/// Reads a picture on another thread and turns it into a PNG of a sensible size, which is what terminals take.
fn load(file: &Path) -> Receiver<Option<Loaded>> {
    let (send, receive) = channel();
    let file = file.to_path_buf();
    std::thread::spawn(move || send.send(read(&file)));
    receive
}

fn read(file: &Path) -> Option<Loaded> {
    if fs::metadata(file).ok()?.len() < SMALL {
        let png = fs::read(file).ok()?;
        if let Some((width, height)) = png_size(&png)
            && width.max(height) <= LARGEST
        {
            return Some(Loaded { png, width, height });
        }
    }
    let dir = paste::fresh()?;
    let out = dir.join("view.png");
    let size = LARGEST.to_string();
    if cfg!(target_os = "macos") {
        let _ = paste::upright(file, &out, LARGEST, "public.png")
            || paste::finishes(Command::new("/usr/bin/sips").args(["-s", "format", "png", "-Z", &size]).arg(file).arg("--out").arg(&out));
    } else {
        // Told what it is, this tool does not guess from what the file says about itself.
        let kind = file.extension()?.to_str()?.to_lowercase();
        paste::finishes(Command::new("convert").arg(format!("{kind}:{}", file.display())).args(["-auto-orient", "-resize", &format!("{size}x{size}>")]).arg(&out));
    }
    let png = fs::read(&out);
    let _ = fs::remove_dir_all(&dir);
    let png = png.ok()?;
    let (width, height) = png_size(&png)?;
    Some(Loaded { png, width, height })
}

fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    let head = png.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let number = |at: usize| Some(u32::from_be_bytes(head.get(at..at + 4)?.try_into().ok()?));
    Some((number(8)?, number(12)?)).filter(|(width, height)| *width > 0 && *height > 0)
}

pub fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let bits = three.iter().fold(0, |bits, byte| bits << 8 | *byte as u32) << (8 * (3 - three.len()));
        for i in 0..4 {
            text.push(if i <= three.len() { LETTERS[(bits >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_for_pictures() {
        for (plain, coded) in [("", ""), ("M", "TQ=="), ("Ma", "TWE="), ("Man", "TWFu"), ("Many hands", "TWFueSBoYW5kcw==")] {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
    }
}
