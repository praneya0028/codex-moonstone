//! The screen in memory: one small copyable value per cell.

use crate::color::Color;

pub const BOLD: u16 = 1;
pub const DIM: u16 = 2;
pub const ITALIC: u16 = 4;
pub const UNDERLINE: u16 = 8;
pub const INVERSE: u16 = 16;
pub const HIDDEN: u16 = 32;
pub const STRIKE: u16 = 64;
pub const BLINK: u16 = 128;
pub const OVERLINE: u16 = 256;
/// Fancy underlines cannot be repainted exactly, so those cells are never touched.
pub const LOCKED: u16 = 512;

const SGR: [(u16, &str); 9] = [(BOLD, ";1"), (DIM, ";2"), (ITALIC, ";3"), (UNDERLINE, ";4"), (BLINK, ";5"), (INVERSE, ";7"), (HIDDEN, ";8"), (STRIKE, ";9"), (OVERLINE, ";53")];

/// A character, or from here on up an entry in the table of longer sequences such as emoji families.
pub const LONG: u32 = 0x11_0000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    pub glyph: u32,
    pub fg: Color,
    pub bg: Color,
    pub at: u16,
    pub link: u16,
    /// Columns this character takes. The second half of a wide one has zero.
    pub width: u8,
}

impl Default for Cell {
    fn default() -> Self {
        Cell::of(' ')
    }
}

impl Cell {
    pub const fn of(ch: char) -> Self {
        Cell { glyph: ch as u32, fg: Color::NONE, bg: Color::NONE, at: 0, link: 0, width: 1 }
    }

    pub const fn fg(self, fg: Color) -> Self {
        Cell { fg, ..self }
    }

    pub const fn bg(self, bg: Color) -> Self {
        Cell { bg, ..self }
    }

    pub const fn at(self, at: u16) -> Self {
        Cell { at, ..self }
    }

    pub const fn with(self, ch: char) -> Self {
        Cell { glyph: ch as u32, width: 1, ..self }
    }

    /// The columns after the first one of a wide character, in the same style.
    pub const fn half(self) -> Self {
        Cell { width: 0, ..self.with(' ') }
    }

    pub fn is(&self, ch: char) -> bool {
        self.glyph == ch as u32
    }

    pub fn set(&mut self, ch: char) {
        *self = self.with(ch);
    }

    /// Codex scatters faint stars, single Braille dots, over an empty input box. Letters you type have the color of its text.
    pub fn is_star(&self, text: Color) -> bool {
        (0x2801..=0x28ff).contains(&self.glyph) && self.fg != text
    }

    pub fn has(&self, bits: u16) -> bool {
        self.at & bits != 0
    }

    /// One character per column, so a position in the text is a position on the screen.
    pub fn column(&self) -> char {
        match self.width {
            0 => '\u{200b}',
            _ if self.glyph >= LONG => '\u{fffc}',
            _ => char::from_u32(self.glyph).unwrap_or(' '),
        }
    }

    pub fn style(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(b"\x1b[0");
        for (bit, code) in SGR {
            if self.has(bit) {
                out.extend_from_slice(code.as_bytes());
            }
        }
        for (base, color) in [(38, self.fg), (48, self.bg)] {
            if color.is_rgb() {
                let [r, g, b] = color.channels();
                out.extend_from_slice(format!(";{base};2;{r};{g};{b}").as_bytes());
            } else if !color.is_none() {
                out.extend_from_slice(format!(";{base};5;{}", color.0 - 1).as_bytes());
            }
        }
        out.push(b'm');
    }

    pub fn same_style(&self, other: &Cell) -> bool {
        self.fg == other.fg && self.bg == other.bg && self.at == other.at
    }
}

#[derive(Clone)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
}

impl Grid {
    pub fn new(cols: usize, rows: usize) -> Self {
        Grid { cols, rows, cells: vec![Cell::default(); cols * rows] }
    }

    pub fn row(&self, y: usize) -> &[Cell] {
        &self.cells[y * self.cols..(y + 1) * self.cols]
    }
}
/// As much of a line as there is room for, with dots where it was cut.
pub fn cut(cells: &[Cell], room: usize, dots: Cell) -> Vec<Cell> {
    if cells.len() <= room {
        return cells.to_vec();
    }
    let mut line = cells[..room.saturating_sub(1)].to_vec();
    // A wide character is never cut in two.
    if cells[line.len()].width == 0 {
        line.pop();
    }
    line.push(dots.with('…'));
    line
}
