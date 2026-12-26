//! `/notes`: a sheet next to your chat. You type on it or draw with the mouse. A drawing is made of letters with dots, so it is part of the
//! text and comes along when you copy or export it. Every project has a sheet of its own, and one is there everywhere.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::color::{Color, Theme};
use crate::config;
use crate::grid::*;
use crate::keys;
use crate::pictures::base64;
use crate::screen::Screen;

type Area = (usize, usize, usize, usize);

/// Columns you can write in, and what the frame needs around them.
const WIDE: usize = 72;
const EDGE: usize = 3;
const HEAD: usize = 3;
const FOOT: usize = 4;
pub const LEAST: (usize, usize) = (WIDE + EDGE * 2 + 2, 14);
/// It is written down when you pause.
const PAUSE_MS: i64 = 700;
const TELLS_MS: i64 = 4000;
const MOST_UNDO: usize = 200;
const MOST_LINES: usize = 20_000;
const FIRST_DOTS: char = '\u{2800}';

/// What you want done with it.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// Put into the box of Codex. You send it yourself.
    Hand(String),
    /// The answer of Codex that is on the screen, for the sheet.
    Answer,
    /// For a terminal that keeps the clipboard itself.
    Copy(Vec<u8>),
}

#[derive(Default)]
struct Sheet {
    title: String,
    file: Option<PathBuf>,
    lines: Vec<String>,
    /// Row and letter of the cursor.
    at: (usize, usize),
    first: usize,
    /// What was in the file when it was read or written last.
    known: String,
    changed_at: Option<i64>,
    /// The file has bytes that are no text. It is kept before anything is written.
    is_odd: bool,
    before: Vec<(Vec<String>, (usize, usize))>,
    /// Letters typed one after the other are taken back together.
    is_typing: bool,
}

struct Stroke {
    points: Vec<(f32, f32)>,
    has_moved: bool,
    erases: bool,
}

#[derive(Default)]
pub struct Notes {
    sheets: Vec<Sheet>,
    page: usize,
    is_open: bool,
    stroke: Option<Stroke>,
    /// Where the text begins on the screen, and how much of it is there.
    text: Area,
    area: Option<Area>,
    tell: Option<(String, i64)>,
    /// Saving has just failed.
    trouble: bool,
}

fn wide(ch: char) -> usize {
    ch.width().unwrap_or(0)
}

fn is_dots(ch: char) -> bool {
    ('\u{2800}'..='\u{28ff}').contains(&ch)
}

impl Sheet {
    fn read(title: String, file: Option<PathBuf>) -> Sheet {
        // One that cannot be read is noticed again before anything is written.
        let (known, is_odd) = file.as_ref().and_then(|file| content(file).ok()).unwrap_or_default();
        let mut sheet = Sheet { title, file, lines: split(&known), known, is_odd, ..Sheet::default() };
        sheet.at = (sheet.lines.len() - 1, sheet.lines[sheet.lines.len() - 1].chars().count());
        sheet
    }

    fn text(&self) -> String {
        let text = self.lines.iter().map(|line| line.trim_end()).collect::<Vec<_>>().join("\n");
        let text = text.trim_end();
        if text.is_empty() { String::new() } else { format!("{text}\n") }
    }

    /// Writes it down. Another tab may have written in the meantime, and nothing of that gets lost.
    fn save(&mut self) -> std::io::Result<()> {
        let Some(file) = &self.file else {
            self.changed_at = None;
            return Ok(());
        };
        let mut text = self.text();
        let (there, is_odd) = content(file)?;
        if there != self.known && there != text {
            let mine: std::collections::HashSet<&str> = text.lines().chain(self.known.lines()).collect();
            let new: Vec<&str> = there.lines().filter(|line| !line.trim().is_empty() && !mine.contains(line)).collect();
            if !new.is_empty() {
                text = format!("{text}\n{}\n", new.join("\n"));
                self.lines = split(&text);
                self.at.0 = self.at.0.min(self.lines.len() - 1);
                self.at.1 = self.at.1.min(self.lines[self.at.0].chars().count());
            }
        }
        if text == there {
            (self.known, self.changed_at) = (text, None);
            return Ok(());
        }
        if is_odd || self.is_odd {
            let kept = file.with_extension("before.md");
            if !kept.exists() {
                fs::copy(file, kept)?;
            }
            self.is_odd = false;
        }
        if let Some(folder) = file.parent() {
            fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
        }
        let draft = file.with_extension(format!("{}.new", std::process::id()));
        let _ = fs::remove_file(&draft);
        let mut out = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&draft)?;
        out.write_all(text.as_bytes())?;
        out.sync_all()?;
        fs::rename(&draft, file)?;
        (self.known, self.changed_at) = (text, None);
        Ok(())
    }

    fn remember(&mut self, is_typing: bool) {
        if !(is_typing && self.is_typing) {
            self.before.push((self.lines.clone(), self.at));
            if self.before.len() > MOST_UNDO {
                self.before.remove(0);
            }
        }
        self.is_typing = is_typing;
    }

    fn byte(&self, row: usize, letter: usize) -> usize {
        self.lines[row].char_indices().nth(letter).map_or(self.lines[row].len(), |(at, _)| at)
    }

    fn column(&self) -> usize {
        self.lines[self.at.0].chars().take(self.at.1).map(wide).sum()
    }

    /// The letter at a column.
    fn letter(&self, row: usize, column: usize) -> usize {
        let mut x = 0;
        for (i, ch) in self.lines[row].chars().enumerate() {
            x += wide(ch);
            if x > column {
                return i;
            }
        }
        self.lines[row].chars().count()
    }

    fn insert(&mut self, text: &str) {
        for ch in text.chars() {
            match ch {
                '\n' if self.lines.len() < MOST_LINES => {
                    let at = self.byte(self.at.0, self.at.1);
                    let rest = self.lines[self.at.0].split_off(at);
                    self.at = (self.at.0 + 1, 0);
                    self.lines.insert(self.at.0, rest);
                }
                '\t' => self.insert("  "),
                ch if ch.is_control() => {}
                ch => {
                    let at = self.byte(self.at.0, self.at.1);
                    self.lines[self.at.0].insert(at, ch);
                    self.at.1 += 1;
                    self.wrap();
                }
            }
        }
    }

    /// A line that has become too long goes on in the next one, from its last word.
    fn wrap(&mut self) {
        let row = self.at.0;
        if self.lines[row].width() <= WIDE || self.lines.len() >= MOST_LINES {
            return;
        }
        let letters: Vec<char> = self.lines[row].chars().collect();
        let mut x = 0;
        let fits = letters
            .iter()
            .take_while(|ch| {
                x += wide(**ch);
                x <= WIDE
            })
            .count();
        let cut = letters[..fits + 1].iter().rposition(|ch| *ch == ' ').map(|at| at + 1).filter(|cut| *cut > 1 && *cut <= fits).unwrap_or(fits);
        let next: String = letters[cut..].iter().collect();
        self.lines[row] = letters[..cut].iter().collect::<String>().trim_end().to_string();
        self.lines.insert(row + 1, next);
        if self.at.1 >= cut {
            self.at = (row + 1, self.at.1 - cut);
        } else {
            self.at.1 = self.at.1.min(self.lines[row].chars().count());
        }
    }

    fn back(&mut self) {
        if self.at.1 > 0 {
            let at = self.byte(self.at.0, self.at.1 - 1);
            self.lines[self.at.0].remove(at);
            self.at.1 -= 1;
        } else if self.at.0 > 0 {
            let line = self.lines.remove(self.at.0);
            self.at = (self.at.0 - 1, self.lines[self.at.0 - 1].chars().count());
            self.lines[self.at.0].push_str(&line);
            self.wrap();
        }
    }

    fn step(&mut self, key: u8) {
        let last = |sheet: &Sheet, row: usize| sheet.lines[row].chars().count();
        match key {
            b'D' if self.at.1 > 0 => self.at.1 -= 1,
            b'D' if self.at.0 > 0 => self.at = (self.at.0 - 1, last(self, self.at.0 - 1)),
            b'C' if self.at.1 < last(self, self.at.0) => self.at.1 += 1,
            b'C' if self.at.0 + 1 < self.lines.len() => self.at = (self.at.0 + 1, 0),
            b'A' | b'B' => {
                let x = self.column();
                let row = if key == b'A' { self.at.0.saturating_sub(1) } else { (self.at.0 + 1).min(self.lines.len() - 1) };
                self.at = (row, self.letter(row, x));
            }
            b'H' => self.at.1 = 0,
            b'F' => self.at.1 = last(self, self.at.0),
            _ => {}
        }
        self.is_typing = false;
    }

    /// Changes the dots of one cell. Your words are never drawn over.
    fn dot(&mut self, x: usize, y: usize, change: impl Fn(u32) -> u32) {
        if x >= WIDE || y >= MOST_LINES {
            return;
        }
        while self.lines.len() <= y {
            self.lines.push(String::new());
        }
        let long = self.lines[y].width();
        if long <= x {
            if change(0) == 0 {
                return;
            }
            self.lines[y].push_str(&" ".repeat(x + 1 - long));
        }
        let letter = self.letter(y, x);
        let at = self.byte(y, letter);
        let Some(old) = self.lines[y][at..].chars().next().filter(|ch| *ch == ' ' || is_dots(*ch)) else { return };
        let dots = change(if old == ' ' { 0 } else { old as u32 - FIRST_DOTS as u32 });
        let new = if dots == 0 { ' ' } else { char::from_u32(FIRST_DOTS as u32 + dots).unwrap_or(' ') };
        self.lines[y].replace_range(at..at + old.len_utf8(), new.encode_utf8(&mut [0; 4]));
    }

    /// A line between two points, in dots.
    fn draw(&mut self, from: (f32, f32), to: (f32, f32)) {
        const BITS: [[u32; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
        let steps = (to.0 - from.0).abs().max((to.1 - from.1).abs()).ceil().max(1.0) as usize;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let (x, y) = ((from.0 + (to.0 - from.0) * t).max(0.0) as usize, (from.1 + (to.1 - from.1) * t).max(0.0) as usize);
            self.dot(x / 2, y / 4, |dots| dots | BITS[y % 4][x % 2]);
        }
    }
}

/// What is in a file, and whether some of it is no text. A file that is not there yet is empty.
fn content(file: &Path) -> std::io::Result<(String, bool)> {
    match fs::read(file) {
        Ok(bytes) => Ok((String::from_utf8_lossy(&bytes).into_owned(), std::str::from_utf8(&bytes).is_err())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(error) => Err(error),
    }
}

fn split(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text.lines().map(|line| line.replace('\t', "  ").chars().filter(|ch| !ch.is_control()).collect()).collect();
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// A place for the notes about a folder that no other folder has.
fn file(folder: &Path) -> Option<PathBuf> {
    let whole = folder.to_string_lossy();
    let sum = whole.bytes().fold(0xcbf2_9ce4_8422_2325u64, |sum, byte| (sum ^ byte as u64).wrapping_mul(0x0100_0000_01b3));
    let name: String = title(folder).chars().map(|ch| if ch.is_alphanumeric() || ch == '-' || ch == '_' { ch } else { '-' }).take(40).collect();
    Some(config::path()?.parent()?.join("notes").join(format!("{name}-{:08x}.md", sum as u32)))
}

fn title(folder: &Path) -> String {
    folder.file_name().map_or_else(|| "home".into(), |name| name.to_string_lossy().chars().filter(|ch| !ch.is_control()).collect())
}

impl Notes {
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn area(&self) -> Option<Area> {
        self.area.filter(|_| self.is_open)
    }

    pub fn show(&mut self, folder: &Path) {
        let everywhere = config::path().and_then(|path| Some(path.parent()?.join("notes").join("everywhere.md")));
        // Read again every time, another tab may have written. Only what could not be saved yet stays as it is.
        if self.unsaved().is_empty() {
            self.sheets = vec![Sheet::read(title(folder), file(folder)), Sheet::read("everywhere".into(), everywhere)];
        }
        (self.is_open, self.stroke, self.tell) = (true, None, None);
    }

    #[cfg(test)]
    pub fn show_blank(&mut self) {
        self.sheets = vec![Sheet::read("shop".into(), None), Sheet::read("everywhere".into(), None)];
        self.is_open = true;
    }

    pub fn shut(&mut self) {
        self.save();
        (self.is_open, self.area, self.stroke) = (false, None, None);
    }

    /// Returns whether everything is safe.
    fn save(&mut self) -> bool {
        let mut is_safe = true;
        for sheet in &mut self.sheets {
            is_safe &= sheet.changed_at.is_none() || sheet.save().is_ok();
        }
        self.trouble |= !is_safe;
        is_safe
    }

    /// The texts that are nowhere but here.
    pub fn unsaved(&self) -> Vec<String> {
        self.sheets.iter().filter(|sheet| sheet.changed_at.is_some()).map(Sheet::text).collect()
    }

    pub fn has_trouble(&mut self) -> bool {
        std::mem::take(&mut self.trouble)
    }

    /// When it is time to save, or to take a message away.
    pub fn due(&self) -> Option<i64> {
        let save = self.sheets.iter().filter_map(|sheet| sheet.changed_at).min().map(|at| at + PAUSE_MS + 1);
        save.into_iter().chain(self.tell.as_ref().map(|tell| tell.1)).min()
    }

    /// Saves after a pause, and tries again when that did not work. Returns whether there is something new to see.
    pub fn tick(&mut self, now: i64) -> bool {
        if self.due().is_none_or(|due| now < due) {
            return false;
        }
        if self.sheets.iter().any(|sheet| sheet.changed_at.is_some_and(|at| now - at > PAUSE_MS)) && !self.save() {
            for sheet in self.sheets.iter_mut().filter(|sheet| sheet.changed_at.is_some()) {
                // The next try has more time.
                sheet.changed_at = Some(now + TELLS_MS);
            }
        }
        self.tell = self.tell.take().filter(|tell| now < tell.1);
        self.is_open
    }

    fn say(&mut self, text: impl Into<String>, now: i64) {
        self.tell = Some((text.into(), now + TELLS_MS));
    }

    /// Text that you paste, or an answer of Codex.
    pub fn add(&mut self, text: &str, now: i64) {
        let Some(sheet) = self.sheets.get_mut(self.page) else { return };
        sheet.remember(false);
        sheet.insert(&text.replace("\r\n", "\n").replace('\r', "\n"));
        sheet.changed_at = Some(now);
    }

    pub fn add_answer(&mut self, text: &str, now: i64) {
        if text.trim().is_empty() {
            return self.say("there is no answer yet", now);
        }
        if let Some(sheet) = self.sheets.get_mut(self.page) {
            let end = sheet.lines.len() - 1;
            sheet.at = (end, sheet.lines[end].chars().count());
        }
        let before = if self.sheets[self.page].lines.iter().all(|line| line.trim().is_empty()) { "" } else { "\n\n" };
        self.add(&format!("{before}{}\n", text.trim()), now);
        self.say("the answer is in your notes", now);
    }

    /// Takes every key while it is open.
    pub fn handle(&mut self, input: &[u8], now: i64) -> Vec<Wish> {
        let mut wishes = Vec::new();
        for part in keys::letters(input) {
            if !self.is_open {
                break;
            }
            self.key(part, now, &mut wishes);
        }
        wishes
    }

    fn key(&mut self, part: &[u8], now: i64, wishes: &mut Vec<Wish>) {
        if let Some(mouse) = keys::mouse(part) {
            return self.mouse(mouse, now);
        }
        if keys::is_escape(part) {
            return self.shut();
        }
        if keys::is_passive(part) {
            return;
        }
        let page = self.page;
        let sheet = &mut self.sheets[page];
        let is_ctrl = |letter: u8| keys::is_ctrl(part, letter);
        let mut has_changed = true;
        match part {
            _ if keys::is_enter(part) => {
                sheet.remember(false);
                sheet.insert("\n");
            }
            b"\x7f" | b"\x08" | b"\x1b[127u" => {
                sheet.remember(true);
                sheet.back();
            }
            b"\x1b[3~" => {
                sheet.remember(true);
                let old = sheet.at;
                sheet.step(b'C');
                if sheet.at != old {
                    sheet.back();
                }
            }
            _ if is_ctrl(b'z') => match sheet.before.pop() {
                Some((lines, at)) => (sheet.lines, sheet.at, sheet.is_typing) = (lines, at, false),
                None => has_changed = false,
            },
            _ => has_changed = false,
        }
        if has_changed {
            sheet.changed_at = Some(now);
            return;
        }
        match part {
            _ if is_ctrl(b'c') => self.copy(now, wishes),
            _ if is_ctrl(b'e') => self.export(now),
            _ if is_ctrl(b'a') => wishes.push(Wish::Answer),
            _ if is_ctrl(b't') => {
                let text = self.sheets[page].text();
                if text.is_empty() {
                    return self.say("there is nothing on this sheet yet", now);
                }
                wishes.push(Wish::Hand(text.trim_end().into()));
                self.shut();
            }
            b"\t" => {
                self.save();
                self.page = 1 - page;
            }
            b"\x1b[5~" | b"\x1b[6~" => (0..self.text.3.max(2) - 1).for_each(|_| self.sheets[page].step(if part[2] == b'5' { b'A' } else { b'B' })),
            _ => {
                if let Some(arrow) = b"ABCDHF".iter().find(|arrow| keys::is_arrow(part, **arrow)) {
                    self.sheets[page].step(*arrow);
                } else if let Some(text) = std::str::from_utf8(part).ok().filter(|text| !text.is_empty() && !text.chars().any(char::is_control)) {
                    let sheet = &mut self.sheets[page];
                    sheet.remember(true);
                    sheet.insert(text);
                    sheet.changed_at = Some(now);
                }
            }
        }
    }

    fn mouse(&mut self, mouse: keys::Mouse, now: i64) {
        let (left, top, cols, rows) = self.text;
        let page = self.page;
        if let Some(up) = mouse.wheel() {
            let sheet = &mut self.sheets[page];
            (0..3).for_each(|_| sheet.step(if up { b'A' } else { b'B' }));
            return;
        }
        let is_inside = (left..left + cols).contains(&mouse.x) && (top..top + rows).contains(&mouse.y);
        let first = self.sheets[page].first;
        let cell = (mouse.x.clamp(left, left + cols.max(1) - 1) - left, mouse.y.clamp(top, top + rows.max(1) - 1) - top + first);
        let point = (cell.0 as f32 * 2.0 + 1.0, cell.1 as f32 * 4.0 + 2.0);
        if (mouse.is_left_down() || mouse.is_right_down()) && is_inside {
            self.stroke = Some(Stroke { points: vec![point], has_moved: false, erases: mouse.is_right_down() });
            return;
        }
        if mouse.is_left_down()
            && let Some((x, y, wide, tall)) = self.area
        {
            let is_cross = mouse.y <= y + 1 && (x + wide - 5..x + wide).contains(&mouse.x);
            // A click next to it closes it too.
            if is_cross || !((x..x + wide).contains(&mouse.x) && (y..y + tall).contains(&mouse.y)) {
                return self.shut();
            }
        }
        let Some(stroke) = &mut self.stroke else { return };
        let sheet = &mut self.sheets[page];
        if mouse.is_up() {
            let stroke = self.stroke.take();
            if let Some(Stroke { points, has_moved: true, erases: false }) = &stroke
                && let [.., before, last] = points[..]
            {
                sheet.draw(((before.0 + last.0) / 2.0, (before.1 + last.1) / 2.0), last);
            } else if stroke.is_some_and(|stroke| !stroke.has_moved && !stroke.erases) && cell.1 < sheet.lines.len() {
                // Without a movement it was a click, and the cursor goes there.
                sheet.at = (cell.1, sheet.letter(cell.1, cell.0));
                sheet.is_typing = false;
            }
            return;
        }
        if stroke.points.last() == Some(&point) {
            return;
        }
        if !stroke.has_moved {
            sheet.remember(false);
            stroke.has_moved = true;
        }
        stroke.points.push(point);
        sheet.changed_at = Some(now);
        if stroke.erases {
            for (dx, dy) in [(0, 0), (1, 0), (-1, 0)] {
                sheet.dot(cell.0.saturating_add_signed(dx), cell.1.saturating_add_signed(dy), |_| 0);
            }
            return;
        }
        // The hand moves from cell to cell, so the line is rounded on its way.
        let middle = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        match stroke.points[..] {
            [.., a, b, c] => {
                let (from, to) = (middle(a, b), middle(b, c));
                let mut last = from;
                for i in 1..=8 {
                    let t = i as f32 / 8.0;
                    let curve = ((1.0 - t).powi(2) * from.0 + 2.0 * t * (1.0 - t) * b.0 + t * t * to.0, (1.0 - t).powi(2) * from.1 + 2.0 * t * (1.0 - t) * b.1 + t * t * to.1);
                    sheet.draw(last, curve);
                    last = curve;
                }
            }
            [a, b] => sheet.draw(a, middle(a, b)),
            _ => {}
        }
    }

    fn copy(&mut self, now: i64, wishes: &mut Vec<Wish>) {
        let text = self.sheets[self.page].text();
        if text.is_empty() {
            return self.say("there is nothing on this sheet yet", now);
        }
        let own = std::env::var_os("MOONSTONE_COPY");
        let programs: Vec<(std::ffi::OsString, &[&str])> = match own {
            Some(program) => vec![(program, &[])],
            None => vec![("pbcopy".into(), &[]), ("wl-copy".into(), &[]), ("xclip".into(), &["-selection", "clipboard"])],
        };
        let is_done = programs.iter().any(|(program, args)| {
            let child = Command::new(program).args(*args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
            child.is_ok_and(|mut child| {
                let is_written = child.stdin.take().is_some_and(|mut pipe| pipe.write_all(text.as_bytes()).is_ok());
                is_written && child.wait().is_ok_and(|status| status.success())
            })
        });
        if !is_done {
            // The terminal can do it as well.
            wishes.push(Wish::Copy(format!("\x1b]52;c;{}\x1b\\", base64(text.as_bytes())).into_bytes()));
        }
        self.say("copied", now);
    }

    fn export(&mut self, now: i64) {
        let sheet = &self.sheets[self.page];
        let text = sheet.text();
        if text.is_empty() {
            return self.say("there is nothing on this sheet yet", now);
        }
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return self.say("there is no home folder", now) };
        let folder = Some(home.join("Desktop")).filter(|folder| folder.is_dir()).unwrap_or(home);
        let name = |i: usize| folder.join(if i == 1 { format!("{} notes.md", sheet.title) } else { format!("{} notes {i}.md", sheet.title) });
        // Nothing that is there is written over.
        let made = (1..100).map(name).find_map(|file| Some((fs::OpenOptions::new().write(true).create_new(true).open(&file).ok()?, file)));
        match made.and_then(|(mut out, file)| out.write_all(text.as_bytes()).ok().map(|()| file)) {
            Some(file) => {
                let place = file.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned();
                self.say(format!("saved as {} in {place}", file.file_name().unwrap_or_default().to_string_lossy()), now);
            }
            None => self.say(format!("nothing can be written in {}", folder.display()), now),
        }
    }

    pub fn paint(&mut self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme) {
        let Grid { cols, rows, .. } = *canvas;
        if !self.is_open {
            return;
        }
        if cols < LEAST.0 || rows < LEAST.1 {
            return self.shut();
        }
        let palette = &theme.palette;
        let (wide_all, tall) = ((WIDE + EDGE * 2).min(cols - 2), rows - 2);
        let (left, top) = (cols - wide_all - 1, 1);
        self.area = Some((left, top, wide_all, tall));
        self.text = (left + EDGE, top + HEAD, wide_all - EDGE * 2, tall - HEAD - FOOT);
        let sheet_color = theme.background.map(|back| back.mix(theme.message.unwrap_or(back), 0.55)).unwrap_or(Color::NONE);
        let plain = Cell::default().bg(sheet_color);
        let (quiet, key) = (plain.fg(palette.soft), plain.fg(palette.menu));
        for y in 0..tall {
            for x in 0..wide_all {
                let edge = match (x, y) {
                    (0, 0) => '╭',
                    (x, 0) if x == wide_all - 1 => '╮',
                    (0, y) if y == tall - 1 => '╰',
                    (x, y) if x == wide_all - 1 && y == tall - 1 => '╯',
                    (_, y) if y == 0 || y == tall - 1 => '─',
                    (x, _) if x == 0 || x == wide_all - 1 => '│',
                    _ => ' ',
                };
                let near = (x.min(wide_all - 1 - x) + y.min(tall - 1 - y) * 2) as f64;
                let ink = palette.rule.mix(theme.glow((x + y * 2) as f64 / 70.0), (1.0 - near / 9.0).clamp(0.0, 1.0));
                canvas.cells[(top + y) * cols + left + x] = Cell::of(edge).fg(ink).bg(sheet_color);
            }
        }
        let mut put = |x: usize, y: usize, text: &str, style: Cell, room: usize| -> usize {
            let cells: Vec<Cell> = screen.cells(text).into_iter().map(|cell| Cell { fg: style.fg, at: style.at, bg: style.bg, ..cell }).take(room.min(cols - x)).collect();
            canvas.cells[y * cols + x..y * cols + x + cells.len()].copy_from_slice(&cells);
            cells.len()
        };
        let (x, y, width, height) = self.text;
        let used = put(x, top + 1, "NOTES", key.at(BOLD), width) + 2;
        let mut at = x + used;
        for (i, sheet) in self.sheets.iter().enumerate() {
            at += put(at, top + 1, &sheet.title, if i == self.page { plain.at(BOLD) } else { quiet }, (x + width).saturating_sub(at + 14)) + 2;
        }
        let saved = if self.sheets[self.page].changed_at.is_some() { "" } else { "saved" };
        put(x + width - 9, top + 1, saved, quiet, 5);
        put(left + wide_all - 3, top + 1, "×", quiet, 1);

        let sheet = &mut self.sheets[self.page];
        sheet.first = sheet.first.clamp((sheet.at.0 + 1).saturating_sub(height), sheet.at.0);
        if sheet.lines.iter().all(|line| line.trim().is_empty()) {
            put(x, y, " Write something, or draw with the mouse", quiet, width);
        }
        for (k, line) in sheet.lines.iter().enumerate().skip(sheet.first).take(height) {
            let style = if line.starts_with('#') { key.at(BOLD) } else { plain };
            put(x, y + k - sheet.first, line, style, width);
        }
        let (row, column) = (sheet.at.0 - sheet.first, sheet.column().min(width - 1));
        for (k, line) in sheet.lines.iter().enumerate().skip(sheet.first).take(height) {
            let mut at = 0;
            for ch in line.chars() {
                if is_dots(ch) && at < width {
                    let cell = &mut canvas.cells[(y + k - sheet.first) * cols + x + at];
                    cell.fg = theme.glow((at + k) as f64 / 60.0);
                }
                at += wide(ch);
            }
        }
        let cursor = &mut canvas.cells[(y + row) * cols + x + column];
        (cursor.bg, cursor.fg) = (palette.menu, theme.background.unwrap_or(Color::rgb(0x14161c)));

        let mut put = |x: usize, y: usize, text: &str, style: Cell, room: usize| -> usize {
            let cells: Vec<Cell> = screen.cells(text).into_iter().map(|cell| Cell { fg: style.fg, at: style.at, bg: style.bg, ..cell }).take(room.min(cols - x)).collect();
            canvas.cells[y * cols + x..y * cols + x + cells.len()].copy_from_slice(&cells);
            cells.len()
        };
        let foot = top + tall - 3;
        if let Some((tell, _)) = &self.tell {
            put(x, foot, &format!("● {tell}"), plain.fg(palette.good), width);
        } else {
            let mut at = x;
            for (name, about) in [("Ctrl+A", "add the answer you see"), ("Ctrl+T", "hand it to Codex"), ("Tab", "other sheet")] {
                if at + name.len() + about.len() + 2 > x + width {
                    break;
                }
                at += put(at, foot, name, key, 10) + 1;
                at += put(at, foot, about, quiet, 30) + 3;
            }
        }
        let mut at = x;
        for (name, about) in [("Ctrl+C", "copy"), ("Ctrl+E", "export"), ("Ctrl+Z", "undo"), ("Esc", "close"), ("right button", "erase")] {
            if at + name.len() + about.len() + 2 > x + width {
                break;
            }
            at += put(at, foot + 1, name, key, 14) + 1;
            at += put(at, foot + 1, about, quiet, 30) + 3;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes(name: &str) -> (Notes, PathBuf) {
        let folder = std::env::temp_dir().join(format!("moonstone-notes-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let sheet = |title: &str| Sheet::read(title.into(), Some(folder.join("notes").join(format!("{title}.md"))));
        let notes = Notes { sheets: vec![sheet("shop"), sheet("everywhere")], is_open: true, ..Notes::default() };
        (notes, folder)
    }

    fn look(notes: &mut Notes) -> String {
        let (mut canvas, mut screen) = (Grid::new(160, 40), Screen::new(160, 40));
        notes.paint(&mut canvas, &mut screen, &Theme::named(""));
        (0..40).map(|y| screen.text(canvas.row(y)) + "\n").collect()
    }

    #[test]
    fn writes_and_takes_back() {
        let (mut notes, folder) = notes("writes");
        notes.handle("# Plan é你🙏\rone two".as_bytes(), 1);
        assert_eq!(notes.sheets[0].text(), "# Plan é你🙏\none two\n");
        notes.handle(b"\x1b[A\x1b[H>\x1b[F\x7f\x1b[D\x1b[3~", 2);
        assert_eq!(notes.sheets[0].text(), "># Plan é\none two\n");
        notes.handle(b"\x1a\x1a\x1a\x1a\x1a\x1a\x1a", 3);
        assert_eq!(notes.sheets[0].text(), "");
        // A long line goes on in the next one, whole words only.
        notes.handle(&b"word ".repeat(40), 4);
        assert!(notes.sheets[0].lines.iter().all(|line| line.width() <= WIDE && line.trim().split(' ').all(|word| word == "word")));
        assert_eq!(notes.sheets[0].text().split_whitespace().count(), 40);
        notes.handle(&b"\x7f".repeat(400), 5);
        assert_eq!((notes.sheets[0].text().as_str(), notes.sheets[0].at), ("", (0, 0)));
        fs::remove_dir_all(folder).ok();
    }

    #[test]
    fn draws_around_words() {
        let (mut notes, folder) = notes("draws");
        notes.handle(b"hello", 1);
        look(&mut notes);
        let (left, top, ..) = notes.text;
        let at = |x: usize, y: usize, button: u8, end: char| format!("\x1b[<{button};{};{}{end}", left + x + 1, top + y + 1);
        // A stroke through the word and beyond it.
        let stroke: String = (0..20).map(|x| at(x, x / 5, if x == 0 { 0 } else { 32 }, 'M')).collect::<String>() + &at(19, 3, 0, 'm');
        notes.handle(stroke.as_bytes(), 2);
        let text = notes.sheets[0].text();
        assert!(text.starts_with("hello") && text.chars().filter(|ch| is_dots(*ch)).count() > 12, "{text}");
        assert_eq!(notes.sheets[0].lines.len(), 4);
        // The other button takes dots away, and only dots.
        let wipe: String = (0..20).map(|x| at(x, x / 5, if x == 0 { 2 } else { 34 }, 'M')).collect::<String>() + &at(19, 3, 2, 'm');
        notes.handle(wipe.as_bytes(), 3);
        assert_eq!(notes.sheets[0].text(), "hello\n");
        notes.handle(b"\x1a", 4);
        assert_eq!(notes.sheets[0].text(), text);
        // A click only moves the cursor.
        notes.handle((at(2, 0, 0, 'M') + &at(2, 0, 0, 'm') + "X").as_bytes(), 5);
        assert!(notes.sheets[0].text().starts_with("heXllo"));
        fs::remove_dir_all(folder).ok();
    }

    #[test]
    fn nothing_gets_lost() {
        let (mut notes, folder) = notes("lost");
        let file = folder.join("notes/shop.md");
        notes.handle(b"mine", 1000);
        assert!(!file.exists() && !notes.tick(1000 + PAUSE_MS));
        assert!(notes.tick(1000 + PAUSE_MS + 1) && notes.due().is_none());
        assert_eq!(fs::read_to_string(&file).unwrap(), "mine\n");
        // Another tab has added a line.
        fs::write(&file, "mine\ntheirs\n").unwrap();
        notes.handle(b" too", 3000);
        notes.shut();
        assert_eq!(fs::read_to_string(&file).unwrap(), "mine too\n\ntheirs\n");
        let mode = std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&file).unwrap().permissions());
        assert_eq!(mode & 0o777, 0o600);
        fs::remove_dir_all(folder).ok();
    }

    #[test]
    fn a_failed_save_keeps_the_text() {
        let (mut notes, folder) = notes("failed");
        // Where the folder should be there is a file.
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("notes"), "in the way").unwrap();
        notes.handle(b"important", 1000);
        notes.shut();
        assert!(notes.has_trouble() && !notes.has_trouble());
        assert_eq!(notes.unsaved(), ["important\n"]);
        // Opened again it is still there, and as soon as it works it is saved.
        notes.show(&folder);
        assert!(look(&mut notes).contains("important"));
        notes.tick(1000 + PAUSE_MS + 1);
        assert!(notes.has_trouble());
        fs::remove_file(folder.join("notes")).unwrap();
        notes.tick(20_000);
        assert!(notes.unsaved().is_empty() && fs::read_to_string(folder.join("notes/shop.md")).unwrap() == "important\n");
        fs::remove_dir_all(folder).ok();
    }

    #[test]
    fn a_strange_file_is_kept() {
        let (_, folder) = notes("strange");
        let file = folder.join("notes/shop.md");
        fs::create_dir_all(folder.join("notes")).unwrap();
        fs::write(&file, b"old \xff text\n").unwrap();
        let mut notes = Notes { sheets: vec![Sheet::read("shop".into(), Some(file.clone()))], is_open: true, ..Notes::default() };
        notes.handle(b"new ", 1);
        notes.shut();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("new") && text.contains("old") && text.contains("text"));
        assert_eq!(fs::read(folder.join("notes/shop.before.md")).unwrap(), b"old \xff text\n");
        fs::remove_dir_all(folder).ok();
    }

    #[test]
    fn gives_it_away() {
        let (mut notes, folder) = notes("gives");
        assert!(notes.handle(b"\x14", 1).is_empty() && notes.is_open());
        assert_eq!(notes.handle(b"\x01", 1), [Wish::Answer]);
        notes.add_answer("  All **done**.\r\nNice.  ", 2);
        assert!(look(&mut notes).contains("the answer is in your notes"));
        assert_eq!(notes.handle(b"\x14", 3), [Wish::Hand("All **done**.\nNice.".into())]);
        assert!(!notes.is_open());
        fs::remove_dir_all(folder).ok();
    }

    #[test]
    fn fits_every_window() {
        let (mut notes, folder) = notes("fits");
        notes.add(&"a long line with 你好 and words, ".repeat(60), 1);
        for (cols, rows) in [(80, 14), (81, 24), (211, 63), (300, 20)] {
            let (mut canvas, mut screen) = (Grid::new(cols, rows), Screen::new(cols, rows));
            for key in [&b"\x1b[5~"[..], b"\x1b[6~", b"\t", b"\t", b"\x1b[<64;9;9M", b"\x1b[<0;999;999M", b"\x1b[<35;1;1M"] {
                notes.handle(key, 2);
                notes.is_open = true;
                notes.paint(&mut canvas, &mut screen, &Theme::named(""));
                assert!(notes.is_open());
            }
        }
        notes.paint(&mut Grid::new(79, 30), &mut Screen::new(79, 30), &Theme::named(""));
        assert!(!notes.is_open());
        fs::remove_dir_all(folder).ok();
    }
}
