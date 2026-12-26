//! Puts the companion on the terminal as real pictures. Equal moments are drawn once and kept, so a longer wait costs
//! nothing after the first two seconds.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};

use crate::color::{Color, Theme};
use crate::pictures::base64;
use crate::screen::Placed;
use crate::sprite::{self, CORE_BOOT, CORE_TURN, Pose};

/// The numbers of our pictures in the terminal. Codex counts from 49408.
pub const IDS: [u32; ACTORS] = [0x6d6f_6f01, 0x6d6f_6f02, 0x6d6f_6f03, 0x6d6f_6f04, 0x6d6f_6f05];
pub const ACTORS: usize = 5;
/// Letters of all kept pictures together.
const MOST_KEPT: usize = 24 << 20;
/// Pixels the large reactor has in one row at most. More would only cost time.
const FINEST_CORE: f64 = 17.0;
const PAINTERS: usize = 2;
/// No terminal cell needs a finer picture than this, in pixels.
const LARGEST_CELL: f64 = 64.0;
/// The wave changes all the time, so it is lighter.
const WAVE_CELL: f64 = 24.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Look {
    Companion(Pose),
    /// Its face where an answer starts, in two cells.
    Face(Pose),
    /// The live wave: how much happens, and where it is in its turn.
    Pulse(u8, u8),
    /// The small reactor next to the title.
    Badge(u8),
    /// The large one. First the pictures of its start, then those of its turn.
    Core(u8),
    /// The chess board, by the number of its picture.
    Board(u32),
}

/// What should be on the screen, and where: column, row, columns and rows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wish {
    pub look: Look,
    pub area: (usize, usize, usize, usize),
}

impl Wish {
    fn actor(&self) -> usize {
        match self.look {
            Look::Companion(_) | Look::Badge(_) => 0,
            Look::Face(_) => 1,
            Look::Pulse(..) => 2,
            Look::Core(_) => 3,
            Look::Board(_) => 4,
        }
    }
}

#[derive(Default)]
pub struct Stage {
    pub name: &'static str,
    pub shown: [Option<Wish>; ACTORS],
    /// They still have the colors from before.
    is_old: [bool; ACTORS],
    /// Nobody knows whether the terminal still has them.
    is_doubted: [bool; ACTORS],
    /// By what it shows and how many cells it has.
    kept: HashMap<(Look, usize, usize), String>,
    kept_size: usize,
    /// What the kept pictures were drawn for: the size of a cell and the colors.
    made_for: Option<((f64, f64), [Color; 3])>,
    /// One for the middle of a new chat and one for the right side, the one in use first.
    cores: Vec<Core>,
    /// The newest picture of the chess board.
    pub board: Option<(u32, String)>,
}

/// The large reactor is drawn ahead of time by threads of its own, so no key ever waits for it.
struct Core {
    size: (usize, usize),
    ready: Vec<Option<String>>,
    more: Receiver<(usize, String)>,
}

impl Core {
    fn start(name: &'static str, theme: &Theme, size: (usize, usize)) -> Core {
        let count = CORE_BOOT + CORE_TURN;
        let (send, more) = channel();
        for first in 0..PAINTERS {
            let (send, theme) = (send.clone(), theme.clone());
            std::thread::spawn(move || {
                for i in (first..count).step_by(PAINTERS) {
                    let (boot, step) = if i < CORE_BOOT { (i as f32 / CORE_BOOT as f32, 0) } else { (1.0, i - CORE_BOOT) };
                    if send.send((i, base64(&sprite::core(name, &theme, boot, step, size).png(1.0)))).is_err() {
                        return;
                    }
                }
            });
        }
        Core { size, ready: vec![None; count], more }
    }
}

/// Sends a picture and puts it where the cursor is. The cursor stays.
pub fn show(id: u32, data: &str, cols: usize, rows: usize, out: &mut Vec<u8>) {
    let mut pieces = data.as_bytes().chunks(4096).peekable();
    let mut head = format!("a=T,t=d,f=100,i={id},c={cols},r={rows},C=1,q=2,");
    while let Some(piece) = pieces.next() {
        out.extend_from_slice(format!("\x1b_G{head}m={};", u8::from(pieces.peek().is_some())).as_bytes());
        out.extend_from_slice(piece);
        out.extend_from_slice(b"\x1b\\");
        head = "q=2,".into();
    }
}

fn delete(actor: usize, out: &mut Vec<u8>) {
    out.extend_from_slice(format!("\x1b_Ga=d,d=I,i={},q=2;\x1b\\", IDS[actor]).as_bytes());
}

/// Not every terminal tells the size of its cells.
pub fn cell_of(cell: (f64, f64)) -> (f64, f64) {
    if cell.0 > 0.0 && cell.1 > 0.0 { cell } else { (8.0, 16.0) }
}

pub fn place(area: (usize, usize, usize, usize)) -> Placed {
    Placed { x: area.0, y: area.1, cols: area.2, rows: area.3, hash: 0 }
}

impl Stage {
    /// Whether the whole start of the large reactor can be shown. The first call for a new size starts to draw it.
    pub fn is_core_ready(&mut self, theme: &Theme, cell: (f64, f64), (cols, rows): (usize, usize)) -> bool {
        self.renew(theme, cell);
        let (wide, tall) = cell_of(cell);
        let fine = (FINEST_CORE / tall).min(1.0);
        let size = ((cols as f64 * wide * fine).round() as usize, (rows as f64 * tall * fine).round() as usize);
        match self.cores.iter().position(|core| core.size == size) {
            Some(at) => self.cores.swap(0, at),
            None => {
                self.cores.truncate(1);
                self.cores.insert(0, Core::start(self.name, theme, size));
            }
        }
        let core = &mut self.cores[0];
        while let Ok((i, picture)) = core.more.try_recv() {
            core.ready[i] = Some(picture);
        }
        core.ready[..CORE_BOOT + 1].iter().all(Option::is_some)
    }

    /// Draws the one for another place ahead of time, once the one in use is done.
    pub fn prepare_core(&mut self, theme: &Theme, cell: (f64, f64), other: (usize, usize)) {
        if self.cores.len() == 1 && self.cores[0].ready.iter().all(Option::is_some) {
            self.is_core_ready(theme, cell, other);
            // Both can have the same size.
            if self.cores.len() > 1 {
                self.cores.swap(0, 1);
            }
        }
    }

    /// Whether this can be shown at once.
    fn has(&self, wish: &Wish) -> bool {
        let Look::Core(i) = wish.look else { return true };
        self.cores.first().is_some_and(|core| core.ready.get(i as usize).is_some_and(Option::is_some))
    }

    /// The terminal may have been built again from its text alone, as Orca does with a tab you come back to. Then every picture is gone.
    /// Without haste they are only sent again when you do not type.
    pub fn doubt(&mut self, at_once: bool) {
        if at_once {
            self.is_old = [true; ACTORS];
        }
        self.is_doubted = [true; ACTORS];
    }

    /// Another companion comes.
    pub fn cast(&mut self, name: &'static str) {
        if self.name != name {
            (self.name, self.kept_size) = (name, 0);
            self.cores.clear();
            self.kept.clear();
            self.is_old = [true; ACTORS];
        }
    }

    /// Whether your assistant is there, large or small.
    pub fn is_at(&self, x: usize, y: usize) -> bool {
        [0, 3].iter().filter_map(|&actor| self.shown[actor]).any(|Wish { area: (left, top, cols, rows), .. }| (left..left + cols).contains(&x) && (top..top + rows).contains(&y))
    }

    /// It is only needed on an empty screen.
    pub fn drop_core(&mut self) {
        self.cores.clear();
    }

    /// Other colors or another size of the cells need other pictures.
    fn renew(&mut self, theme: &Theme, cell: (f64, f64)) {
        let palette = &theme.palette;
        let made_for = Some((cell, [palette.body, palette.lit, palette.aurora[3]]));
        if self.made_for != made_for || self.kept_size > MOST_KEPT {
            self.kept.clear();
            self.kept_size = 0;
            // A new size of the cells is noticed where the large one starts.
            if self.made_for.map(|(_, colors)| colors) != made_for.map(|(_, colors)| colors) {
                self.cores.clear();
            }
            if self.made_for != made_for {
                self.is_old = [true; ACTORS];
            }
            self.made_for = made_for;
        }
    }

    /// Takes away what is not wanted any more or wanted somewhere else. Returns the cells that have to be drawn again.
    pub fn leave(&mut self, wishes: &[Wish], out: &mut Vec<u8>) -> Vec<Placed> {
        let mut left = Vec::new();
        for actor in 0..self.shown.len() {
            let Some(old) = self.shown[actor] else { continue };
            if !wishes.iter().any(|wish| wish.actor() == actor && wish.area == old.area) {
                // One that only moves is replaced in one go, so there is no moment without it.
                if !wishes.iter().any(|wish| wish.actor() == actor && self.has(wish)) {
                    delete(actor, out);
                    self.shown[actor] = None;
                }
                left.push(place(old.area));
            }
        }
        left
    }

    /// Returns whether something has to wait for the end of your typing. Draws what is new. `touched` tells for each wish whether cells below it were written, because that wipes a picture.
    pub fn place(&mut self, wishes: &[Wish], touched: &[bool], theme: &Theme, cell: (f64, f64), is_typing: bool, out: &mut Vec<u8>) -> bool {
        self.renew(theme, cell);
        let mut waits = false;
        for (wish, touched) in wishes.iter().zip(touched) {
            let actor = wish.actor();
            let is_due = *touched || self.is_old[actor];
            if self.shown[actor] == Some(*wish) && !is_due && !self.is_doubted[actor] {
                continue;
            }
            // A letter goes first. As long as you type, only the tiny face moves.
            let is_in_place = self.shown[actor].is_some_and(|shown| shown.area == wish.area);
            if is_typing && is_in_place && !is_due && actor != 1 {
                waits = true;
                continue;
            }
            let (x, y, cols, rows) = wish.area;
            let name = self.name;
            let data = if let Look::Board(_) = wish.look {
                let Some((_, picture)) = &self.board else { continue };
                picture
            } else if let Look::Core(i) = wish.look {
                // One that is not drawn yet is left out. The one before it stays.
                let Some(picture) = self.cores.first().and_then(|core| core.ready.get(i as usize)?.as_ref()) else { continue };
                picture
            } else {
                self.kept.entry((wish.look, cols, rows)).or_insert_with(|| {
                    let (wide, tall) = cell_of(cell);
                    let large = f64::max(tall, wide * 2.0);
                    let small = matches!(wish.look, Look::Companion(_) | Look::Face(_) | Look::Badge(_));
                    // Twice as fine as the screen when its cells are small, so the little ones are sharp on every display.
                    let largest = if let Look::Pulse(..) = wish.look { WAVE_CELL } else { LARGEST_CELL };
                    let fine = if large < 28.0 && small { 2.0 } else { (largest / large).min(1.0) };
                    let size = ((cols as f64 * wide * fine).round() as usize, (rows as f64 * tall * fine).round() as usize);
                    let picture = base64(&match wish.look {
                        Look::Companion(pose) => sprite::companion(name, theme, pose, size).png(pose.wake as f32 / 16.0),
                        Look::Face(pose) => sprite::face(name, theme, pose, size).png(1.0),
                        Look::Pulse(level, step) => sprite::pulse(theme, level as usize, step as usize, (cols, rows), size).png(1.0),
                        Look::Badge(step) => sprite::badge(theme, step as usize, size).png(1.0),
                        Look::Core(_) | Look::Board(_) => Vec::new(),
                    });
                    self.kept_size += picture.len();
                    picture
                })
            };
            out.extend_from_slice(format!("\x1b7\x1b[{};{}H", y + 1, x + 1).as_bytes());
            show(IDS[actor], data, cols, rows, out);
            out.extend_from_slice(b"\x1b8");
            self.shown[actor] = Some(*wish);
            (self.is_old[actor], self.is_doubted[actor]) = (false, false);
        }
        waits
    }

    #[cfg(test)]
    pub fn areas(&self) -> [Option<(usize, usize, usize, usize)>; ACTORS] {
        self.shown.map(|wish| Some(wish?.area))
    }

    /// Takes both pictures away for good, after a fault, whatever was known about them.
    pub fn clear(&mut self, out: &mut Vec<u8>) {
        if self.shown.iter().any(Option::is_some) {
            for actor in 0..self.shown.len() {
                delete(actor, out);
            }
        }
        self.forget();
    }

    /// Codex gave its screen back to the shell, and our pictures went with it.
    pub fn forget(&mut self) {
        self.shown = [None; ACTORS];
    }
}

/// Whether this terminal shows pictures.
pub fn is_supported() -> bool {
    shows_pictures(|name| std::env::var(name).unwrap_or_default())
}

/// Codex's own rules, without the ways that need more than a plain terminal. A program started from kitty inherits kitty's names, so
/// those only count when no other terminal gives its own.
fn shows_pictures(value: impl Fn(&str) -> String) -> bool {
    let set = |name: &str| !value(name).is_empty();
    let term = value("TERM");
    // Far away every picture has to travel, so the simple look is the fast one there.
    let far = set("SSH_CONNECTION") || set("SSH_TTY");
    if far || set("TMUX") || set("STY") || set("ZELLIJ") || term.starts_with("screen") || term.starts_with("tmux") || value("MOONSTONE_PICTURES") == "0" {
        return false;
    }
    match value("TERM_PROGRAM").to_lowercase().as_str() {
        "orca" => value("ORCA_IMAGE_PROTOCOL") == "kitty",
        "ghostty" | "wezterm" => true,
        "" if set("KITTY_WINDOW_ID") || set("WEZTERM_EXECUTABLE") || set("GHOSTTY_RESOURCES_DIR") => true,
        _ => term == "xterm-kitty" || term == "xterm-ghostty",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_who_shows_pictures() {
        let shows = |names: &[(&str, &str)]| shows_pictures(|name| names.iter().find(|(known, _)| *known == name).map(|(_, value)| value.to_string()).unwrap_or_default());
        assert!(shows(&[("TERM_PROGRAM", "Orca"), ("ORCA_IMAGE_PROTOCOL", "kitty")]) && shows(&[("TERM_PROGRAM", "ghostty")]));
        assert!(shows(&[("KITTY_WINDOW_ID", "1"), ("TERM", "xterm-kitty")]) && shows(&[("KITTY_WINDOW_ID", "1")]));
        assert!(!shows(&[]) && !shows(&[("TERM_PROGRAM", "Orca")]) && !shows(&[("TERM_PROGRAM", "Apple_Terminal")]));
        // The editor was started from a kitty window.
        assert!(!shows(&[("TERM_PROGRAM", "vscode"), ("KITTY_WINDOW_ID", "1"), ("GHOSTTY_RESOURCES_DIR", "/x"), ("TERM", "xterm-256color")]));
        assert!(!shows(&[("TERM_PROGRAM", "ghostty"), ("TMUX", "x")]) && !shows(&[("TERM_PROGRAM", "ghostty"), ("SSH_TTY", "x")]));
    }
}
