//! Our own commands in the list that Codex opens for `/`. They stand right above those of Codex, look the same and are chosen the same way:
//! with the arrows, Tab, Enter or a click. The list of Codex stays as it is, also when a new version has other commands.

use crate::color::{Color, Theme};
use crate::grid::*;
use crate::keys;
use crate::screen::Screen;

const NAME: usize = 15;
/// Rows of the chat that stay in sight above it.
const KEEPS: usize = 4;
const CHOSEN: f64 = 0.16;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    /// Something in our list has changed.
    Moved,
    /// Does it at once.
    Run(&'static str),
    /// Writes the rest of its name into the box.
    Complete(&'static str),
}

#[derive(Default)]
pub struct Slash {
    /// What you have typed so far.
    typed: String,
    /// Names and what they do.
    shown: Vec<(&'static str, &'static str)>,
    chosen: Option<usize>,
    /// The name Codex had on top when this list came, and whether that one is chosen there now.
    first: Option<String>,
    is_first: bool,
    has_list: bool,
    /// You closed it. It stays away until you type something else.
    is_closed: bool,
    /// Frames of Codex when you typed something that it may not have drawn yet.
    waits_at: Option<u64>,
    /// The first column, columns and the first row.
    place: Option<(usize, usize, usize)>,
}

/// The list of Codex, when there is one: its first row, the chosen one and what that is called.
pub struct Native {
    pub top: usize,
    pub chosen: usize,
    pub name: String,
}

impl Slash {
    /// Rows it takes.
    pub fn rows(&self) -> usize {
        self.place.map_or(0, |_| self.shown.len())
    }

    pub fn area(&self) -> Option<(usize, usize, usize, usize)> {
        self.place.map(|(left, wide, top)| (left, top, wide, self.shown.len()))
    }

    /// Nobody sees it, so no key is for it.
    pub fn rest(&mut self) {
        self.place = None;
    }

    /// Finds what fits to the text in the box. `end` is the row below it, and `is_free` tells that nothing stands there.
    pub fn follow(&mut self, typed: Option<&str>, all: &[(&'static str, &'static str)], native: Option<&Native>, is_free: bool, (left, wide, end): (usize, usize, usize)) {
        self.place = None;
        let Some(typed) = typed.filter(|typed| typed.starts_with('/') && typed[1..].chars().all(|ch| ch.is_ascii_lowercase())) else {
            *self = Slash::default();
            return;
        };
        let is_new = self.typed != typed || self.shown.is_empty() && !self.is_closed;
        if is_new {
            *self = Slash { typed: typed.into(), ..Slash::default() };
        }
        // The list of Codex can come a moment later than the letter.
        if is_new || native.is_some() != self.has_list {
            (self.has_list, self.first) = (native.is_some(), native.map(|native| native.name.clone()));
            // A list that we do not know could stand there. Then Enter is for that one.
            self.chosen = if native.is_some() || !is_free { None } else { Some(0) };
        }
        self.is_first = native.is_some_and(|native| native.chosen == native.top && Some(&native.name) == self.first.as_ref());
        let room = end.saturating_sub(KEEPS);
        self.shown = all.iter().copied().filter(|(name, _)| name.starts_with(typed)).take(room).collect();
        if self.shown.is_empty() || self.is_closed || wide < NAME * 2 {
            return;
        }
        self.chosen = self.chosen.map(|at| at.min(self.shown.len() - 1));
        self.place = Some((left, wide, end - self.shown.len()));
    }

    /// Takes a key when it is for this list.
    pub fn handle(&mut self, key: &[u8], frames: u64) -> Option<Act> {
        // What was typed so fast that it is not in the box yet belongs to another name.
        if self.waits_at.take_if(|at| *at != frames).is_some() || self.waits_at.is_none() {
            let act = self.choose(key);
            self.waits_at = if act.is_none() && !keys::is_passive(key) { Some(frames) } else { None };
            return act;
        }
        None
    }

    fn choose(&mut self, key: &[u8]) -> Option<Act> {
        self.place?;
        let last = self.shown.len() - 1;
        if keys::is_escape(key) {
            // Codex closes its own list with the same key.
            (self.is_closed, self.place) = (true, None);
            return None;
        }
        match self.chosen {
            Some(at) if keys::is_enter(key) => Some(Act::Run(self.shown[at].0)),
            Some(at) if key == b"\t" => Some(Act::Complete(self.shown[at].0)),
            Some(at) if keys::is_arrow(key, b'A') => {
                if at > 0 || !self.has_list {
                    self.chosen = Some(at.checked_sub(1).unwrap_or(last));
                    return Some(Act::Moved);
                }
                // From our first one Codex goes on with its last one.
                self.chosen = None;
                None
            }
            Some(at) if keys::is_arrow(key, b'B') => {
                self.chosen = if at < last {
                    Some(at + 1)
                } else if self.has_list {
                    None
                } else {
                    Some(0)
                };
                Some(Act::Moved)
            }
            None if keys::is_arrow(key, b'A') && self.is_first => {
                self.chosen = Some(last);
                Some(Act::Moved)
            }
            _ => None,
        }
    }

    /// The command in this cell of the window.
    pub fn at(&self, x: usize, y: usize) -> Option<&'static str> {
        let (left, wide, top) = self.place?;
        ((left..left + wide).contains(&x) && y >= top).then(|| self.shown.get(y - top))?.map(|shown| shown.0)
    }

    /// What has to be typed for the rest of this name.
    pub fn missing(&self, name: &'static str) -> &'static str {
        name.get(self.typed.len()..).unwrap_or_default()
    }

    pub fn letters(&self) -> usize {
        self.typed.len()
    }

    pub fn paint(&self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme, native: Option<&Native>) {
        let Some((left, wide, top)) = self.place else { return };
        let palette = &theme.palette;
        let sheet = theme.message.unwrap_or(Color::NONE);
        let cols = canvas.cols;
        let quiet = Cell::default().fg(palette.soft);
        if self.chosen.is_some()
            && let Some(native) = native
        {
            // There is only one chosen row.
            for (x, cell) in canvas.cells[native.chosen * cols + left..native.chosen * cols + left + wide].iter_mut().enumerate() {
                (cell.bg, cell.fg, cell.at) = (sheet, if x < NAME { Color::NONE } else { palette.soft }, 0);
                if x == 0 {
                    cell.set(' ');
                }
            }
        }
        for (i, (name, about)) in self.shown.iter().enumerate() {
            let is_chosen = self.chosen == Some(i);
            let back = if is_chosen { sheet.mix(palette.menu, CHOSEN) } else { sheet };
            let mut text = |text: &str, style: Cell| -> Vec<Cell> { screen.cells(text).into_iter().map(|cell| Cell { fg: style.fg, at: style.at, ..cell }).collect() };
            let key = Cell::default().fg(palette.menu);
            let mut row = text(if is_chosen { "❯ " } else { "  " }, key);
            row.extend(text(name, if is_chosen { key.at(BOLD) } else { Cell::default() }));
            row.resize(NAME + 2, Cell::default());
            row.extend(text(about, if is_chosen { key } else { quiet }));
            let label = if i == 0 { text("Moonstone ", quiet) } else { Vec::new() };
            row = cut(&row, wide.saturating_sub(label.len() + 2), quiet);
            row.resize(wide - label.len(), Cell::default());
            row.extend(label);
            row.iter_mut().for_each(|cell| cell.bg = back);
            let from = (top + i) * cols + left;
            canvas.cells[from..from + wide].copy_from_slice(&row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [(&str, &str); 3] = [("/steps", "one"), ("/chess", "two"), ("/chats", "three")];
    const PLACE: (usize, usize, usize) = (0, 80, 30);

    fn native(at: usize) -> Native {
        Native { top: 22, chosen: 22 + at, name: ["/model", "/fast"][at].into() }
    }

    #[test]
    fn goes_through_both_lists() {
        let mut slash = Slash::default();
        slash.follow(Some("/"), &ALL, Some(&native(0)), true, PLACE);
        assert_eq!((slash.rows(), slash.choose(b"\r"), slash.choose(b"\x1b[B")), (3, None, None));
        // Down in the list of Codex the arrow is not for us, and from its first one it is.
        slash.follow(Some("/"), &ALL, Some(&native(1)), true, PLACE);
        assert_eq!(slash.choose(b"\x1b[A"), None);
        slash.follow(Some("/"), &ALL, Some(&native(0)), true, PLACE);
        assert_eq!((slash.choose(b"\x1b[A"), slash.choose(b"\r")), (Some(Act::Moved), Some(Act::Run("/chats"))));
        assert_eq!((slash.choose(b"\x1bOA"), slash.choose(b"\t")), (Some(Act::Moved), Some(Act::Complete("/chess"))));
        assert_eq!((slash.missing("/chess"), slash.letters()), ("chess", 1));
        // Down again into the list of Codex, and up over our first one to its last one.
        assert_eq!([(); 2].map(|_| slash.choose(b"\x1b[B")), [Some(Act::Moved); 2]);
        assert_eq!(slash.choose(b"\r"), None);
        assert_eq!([(); 4].map(|_| slash.choose(b"\x1b[A")), [Some(Act::Moved), Some(Act::Moved), Some(Act::Moved), None]);
    }

    #[test]
    fn stands_alone_when_codex_has_nothing() {
        let mut slash = Slash::default();
        slash.follow(Some("/ch"), &ALL, None, true, PLACE);
        assert_eq!((slash.rows(), slash.choose(b"\r")), (2, Some(Act::Run("/chess"))));
        assert_eq!((slash.choose(b"\x1b[A"), slash.choose(b"\r")), (Some(Act::Moved), Some(Act::Run("/chats"))));
        assert_eq!([(4, 28), (4, 29), (4, 27), (80, 28)].map(|(x, y)| slash.at(x, y)), [Some("/chess"), Some("/chats"), None, None]);
        // Closed, it stays away until the text is another one.
        assert_eq!(slash.choose(b"\x1b"), None);
        slash.follow(Some("/ch"), &ALL, None, true, PLACE);
        assert_eq!((slash.rows(), slash.choose(b"\r")), (0, None));
        slash.follow(Some("/c"), &ALL, None, true, PLACE);
        assert_eq!(slash.rows(), 2);
        for other in [None, Some("/x"), Some("/steps now"), Some("steps"), Some("/Ch"), Some("")] {
            slash.follow(other, &ALL, None, true, PLACE);
            assert_eq!((slash.rows(), slash.choose(b"\r")), (0, None), "{other:?}");
        }
        // Enter came before the last letters were in the box.
        slash.follow(Some("/ch"), &ALL, None, true, PLACE);
        assert_eq!((slash.handle(b"a", 5), slash.handle(b"\r", 5)), (None, None));
        slash.follow(Some("/cha"), &ALL, None, true, PLACE);
        assert_eq!(slash.handle(b"\r", 6), Some(Act::Run("/chats")));
        // A question of Codex has taken the place of the box.
        slash.follow(Some("/ch"), &ALL, None, true, PLACE);
        slash.rest();
        assert_eq!((slash.rows(), slash.handle(b"\r", 9)), (0, None));
        // Something unknown stands above the box.
        slash.follow(Some("/c"), &ALL, None, false, PLACE);
        assert_eq!((slash.rows(), slash.handle(b"\r", 10)), (2, None));
        // No room.
        slash.follow(Some("/"), &ALL, None, true, (0, 80, 4));
        assert_eq!(slash.rows(), 0);
    }
}
