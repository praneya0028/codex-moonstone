//! Dots and thin lines for the map. The same drawing is a picture or, where a terminal shows none, made of Braille dots. It never stands
//! behind a word: wherever something is written, the drawing leaves a gap.

use std::time::Instant;

use crate::color::{Color, Theme};
use crate::grid::{Cell, Grid};
use crate::pictures::base64;
use crate::sprite::file;
use crate::stage;

/// Column, row, columns and rows.
pub type Area = (usize, usize, usize, usize);
type Point = (f32, f32);

/// Pixels of a cell while something moves and when it rests, and the dots of a cell without pictures.
const COARSE: (usize, usize) = (5, 10);
const FINE: (usize, usize) = (8, 16);
const DOTS: (usize, usize) = (2, 4);
/// Lines, six folders, what you point at and what Codex has just changed.
pub const COLORS: usize = 9;
pub const FOLDERS: std::ops::RangeInclusive<u8> = 1..=6;
pub const CHOSEN: u8 = 7;
pub const CHANGED: u8 = 8;
const LEVELS: usize = 28;
/// The number of its picture in the terminal.
pub const ID: u32 = 0x6d6f_7001;
const FRAME_MS: i64 = 50;
/// It may use a tenth of the time.
const SHARE: f64 = 10.0;
const SLOWEST_MS: i64 = 400;

/// All places are in cells. A radius is in rows.
#[derive(Default)]
pub struct Drawing {
    /// From, to, color and light.
    pub lines: Vec<(Point, Point, u8, f32)>,
    /// Middle, radius, color and light.
    pub dots: Vec<(Point, f32, u8, f32)>,
    /// Nothing moves any more, so it can be as sharp as possible.
    pub is_at_rest: bool,
}

pub fn colors(theme: &Theme) -> [Color; COLORS] {
    let light = [0x7d828c, 0x2f6fd6, 0x7a4fd0, 0x23855a, 0xa06a00, 0xc03a6b, 0x14808f, 0, 0xc25a00].map(Color::rgb);
    let dark = [0x9aa1ad, 0x7fb2ff, 0xb497ff, 0x6fd3a8, 0xf0c674, 0xf28fad, 0x6fd0e0, 0, 0xff9d3c].map(Color::rgb);
    let mut colors = if theme.light { light } else { dark };
    colors[CHOSEN as usize] = theme.palette.menu;
    colors
}

struct Glass {
    size: (usize, usize),
    cell: (usize, usize),
    /// A color and how solid it is, for every pixel.
    pixels: Vec<(u8, f32)>,
}

impl Glass {
    fn draw(drawing: &Drawing, size: (usize, usize), cell: (usize, usize)) -> Glass {
        let (wide, tall) = (size.0 * cell.0, size.1 * cell.1);
        let mut glass = Glass { size, cell, pixels: vec![(0, 0.0); wide * tall] };
        let at = |(x, y): (f32, f32)| (x * cell.0 as f32, y * cell.1 as f32);
        for &(from, to, color, light) in &drawing.lines {
            glass.line(at(from), at(to), color, light);
        }
        for &(middle, r, color, light) in &drawing.dots {
            let ((x, y), (rx, ry)) = (at(middle), (r * cell.1 as f32, r * cell.1 as f32));
            // In a picture of dots even the smallest one is there.
            let (rx, ry) = if cell == DOTS { (rx.max(0.6), ry.max(0.6)) } else { (rx, ry) };
            let range = |middle: f32, r: f32, end: usize| ((middle - r - 1.0).max(0.0) as usize)..((middle + r + 2.0).clamp(0.0, end as f32) as usize);
            for py in range(y, ry, tall) {
                for px in range(x, rx, wide) {
                    let far = ((px as f32 + 0.5 - x).powi(2) + (py as f32 + 0.5 - y).powi(2)).sqrt();
                    let much = (rx - far + 0.5).clamp(0.0, 1.0);
                    let pixel = &mut glass.pixels[py * wide + px];
                    if much > 0.5 || much * light > pixel.1 {
                        *pixel = (color, much * light);
                    }
                }
            }
        }
        glass
    }

    fn line(&mut self, (mut ax, mut ay): (f32, f32), (mut bx, mut by): (f32, f32), color: u8, light: f32) {
        let (wide, tall) = (self.size.0 * self.cell.0, self.size.1 * self.cell.1);
        let is_steep = (by - ay).abs() > (bx - ax).abs();
        if is_steep {
            (ax, ay, bx, by) = (ay, ax, by, bx);
        }
        if ax > bx {
            (ax, ay, bx, by) = (bx, by, ax, ay);
        }
        let end = if is_steep { tall } else { wide } as f32;
        let slope = if bx > ax { (by - ay) / (bx - ax) } else { 0.0 };
        for along in ax.max(0.0) as i32..=bx.min(end - 1.0) as i32 {
            let across = ay + (along as f32 + 0.5 - ax) * slope - 0.5;
            // Two neighbors share the light, so it is smooth.
            for (side, much) in [(across.floor(), 1.0 - across.fract().abs()), (across.floor() + 1.0, across.fract().abs())] {
                let (x, y) = if is_steep { (side as i32, along) } else { (along, side as i32) };
                if x >= 0 && y >= 0 && (x as usize) < wide && (y as usize) < tall {
                    let pixel = &mut self.pixels[y as usize * wide + x as usize];
                    if much * light > pixel.1 {
                        *pixel = (color, much * light);
                    }
                }
            }
        }
    }

    /// Rows of a PNG with a palette. Nothing when there is nothing to see.
    fn cut(&self, clear: &[bool]) -> Option<Vec<u8>> {
        let wide = self.size.0 * self.cell.0;
        let mut rows = Vec::with_capacity((wide + 1) * self.size.1 * self.cell.1);
        let mut is_empty = true;
        for (y, row) in self.pixels.chunks(wide).enumerate() {
            rows.push(0);
            let cells = &clear[y / self.cell.1 * self.size.0..];
            for (x, (color, light)) in row.iter().enumerate() {
                let level = if cells[x / self.cell.0] { (light * LEVELS as f32).round().min(LEVELS as f32) as usize } else { 0 };
                is_empty &= level == 0;
                rows.push(if level == 0 { 0 } else { (1 + *color as usize * LEVELS + level - 1) as u8 });
            }
        }
        (!is_empty).then_some(rows)
    }

    fn braille(&self, (column, row): (usize, usize)) -> Option<(char, u8, f32)> {
        const BITS: [[u32; 2]; 4] = [[1, 8], [2, 16], [4, 32], [64, 128]];
        let wide = self.size.0 * self.cell.0;
        let (mut dots, mut best) = (0, (0, 0.0));
        for (y, bits) in BITS.iter().enumerate() {
            for (x, bit) in bits.iter().enumerate() {
                let pixel = self.pixels[(row * 4 + y) * wide + column * 2 + x];
                if pixel.1 > 0.08 {
                    dots |= bit;
                }
                if pixel.1 > best.1 {
                    best = pixel;
                }
            }
        }
        (dots > 0).then(|| (char::from_u32(0x2800 + dots).unwrap_or(' '), best.0, best.1))
    }
}

/// One drawing for the whole window.
#[derive(Default)]
pub struct Layer {
    glass: Option<Glass>,
    is_fresh: bool,
    /// Cells without words.
    clear: Vec<bool>,
    colors: [Color; COLORS],
    is_light: bool,
    /// The size of the picture that the terminal has.
    shown: Option<(usize, usize)>,
    pixels: Vec<u8>,
    /// Nobody knows whether the terminal still has it.
    pub is_doubted: bool,
    /// Milliseconds that a new picture takes on this computer.
    cost: f64,
}

impl Layer {
    pub fn is_empty(&self) -> bool {
        self.glass.is_none() && self.shown.is_none()
    }

    /// The time from one picture to the next. On a slow computer it moves in larger steps, so your keys never wait for it.
    pub fn pace(&self) -> i64 {
        ((self.cost * SHARE) as i64).clamp(FRAME_MS, SLOWEST_MS)
    }

    /// Takes a new drawing, for a picture or for dots.
    pub fn take(&mut self, drawing: &Drawing, size: (usize, usize), has_pictures: bool) {
        let start = Instant::now();
        self.glass = Some(Glass::draw(
            drawing,
            size,
            if !has_pictures {
                DOTS
            } else if drawing.is_at_rest {
                FINE
            } else {
                COARSE
            },
        ));
        self.is_fresh = true;
        if !drawing.is_at_rest {
            self.cost = self.cost * 0.8 + start.elapsed().as_secs_f64() * 1000.0 * 0.2 * if has_pictures { 1.0 } else { 2.0 };
        }
    }

    pub fn paint_with(&mut self, theme: &Theme) {
        let colors = colors(theme);
        if (self.colors, self.is_light) != (colors, theme.light) {
            (self.colors, self.is_light, self.is_fresh) = (colors, theme.light, true);
        }
    }

    /// Finds out where there is no word. Every word keeps a column of air.
    pub fn look_through(&mut self, canvas: &Grid) {
        let cols = canvas.cols;
        let is_word = |cell: &Cell| !cell.is(' ') || cell.width != 1 || !cell.bg.is_none();
        let mut clear = vec![true; canvas.cells.len()];
        for (y, row) in canvas.cells.chunks(cols).enumerate() {
            for x in (0..cols).filter(|x| is_word(&row[*x])) {
                clear[y * cols + x.saturating_sub(1)..y * cols + (x + 2).min(cols)].fill(false);
            }
        }
        self.is_fresh |= clear != self.clear;
        self.clear = clear;
    }

    /// Draws it with dots, straight into the free cells.
    pub fn dot(&self, canvas: &mut Grid, screen: &mut crate::screen::Screen, theme: &Theme) {
        let Some(glass) = self.glass.as_ref().filter(|glass| glass.size == (canvas.cols, canvas.rows) && glass.cell == DOTS && self.clear.len() == canvas.cells.len()) else {
            return;
        };
        for (at, cell) in canvas.cells.iter_mut().enumerate().filter(|(at, _)| self.clear[*at]) {
            if let Some((dots, color, light)) = glass.braille((at % glass.size.0, at / glass.size.0)) {
                let color = self.colors[color as usize];
                let dots: Cell = screen.cells(dots.encode_utf8(&mut [0; 4]))[0];
                *cell = dots.fg(theme.background.map_or(color, |back| back.mix(color, 0.2 + light as f64 * 0.8)));
            }
        }
    }

    /// Sends it when it has changed or was wiped. `wiped` tells for every cell whether something was written there.
    pub fn place(&mut self, wiped: &[bool], out: &mut Vec<u8>) {
        let Some(glass) = self.glass.as_ref().filter(|glass| glass.cell != DOTS && glass.size.0 * glass.size.1 == self.clear.len()) else { return };
        let start = Instant::now();
        let is_wiped = self.is_doubted || self.shown.is_some_and(|size| size != glass.size) || wiped.iter().zip(&self.clear).any(|(wiped, clear)| *wiped && *clear);
        if !self.is_fresh && !is_wiped {
            return;
        }
        let ((cols, rows), (wide, tall)) = (glass.size, glass.cell);
        // Where nothing is to be seen any more an empty picture takes the place. A picture that is only taken away leaves gray cells behind.
        let pixels = glass.cut(&self.clear).or_else(|| self.shown.map(|_| vec![0; (cols * wide + 1) * rows * tall]));
        if let Some(pixels) = pixels.filter(|pixels| is_wiped || *pixels != self.pixels) {
            let palette: Vec<u8> =
                [0; 3].into_iter().chain(self.colors.iter().flat_map(|color| std::iter::repeat_n(color.channels().map(|value| value as u8), LEVELS)).flatten()).collect();
            let solid: Vec<u8> = std::iter::once(0).chain((0..COLORS).flat_map(|_| (1..=LEVELS).map(|level| (level * 255 / LEVELS) as u8))).collect();
            out.extend_from_slice(b"\x1b7\x1b[1;1H");
            stage::show(ID, &base64(&file((cols * wide, rows * tall), 3, &[(b"PLTE", palette), (b"tRNS", solid)], &pixels, 3)), cols, rows, out);
            out.extend_from_slice(b"\x1b8");
            (self.shown, self.pixels) = (Some((cols, rows)), pixels);
        }
        if self.is_fresh && glass.cell == COARSE {
            self.cost += start.elapsed().as_secs_f64() * 1000.0 * 0.2;
        }
        (self.is_fresh, self.is_doubted) = (false, false);
    }

    /// Takes it away. Returns where it was.
    pub fn leave(&mut self, out: &mut Vec<u8>) -> Option<Area> {
        let shown = self.shown.take();
        if shown.is_some() {
            out.extend_from_slice(format!("\x1b_Ga=d,d=I,i={ID},q=2;\x1b\\").as_bytes());
        }
        self.glass = None;
        shown.map(|(cols, rows)| (0, 0, cols, rows))
    }

    /// The screen went away, and the picture with it.
    pub fn forget(&mut self) {
        (self.shown, self.glass) = (None, None);
    }

    #[cfg(test)]
    pub fn area(&self) -> Option<Area> {
        self.shown.map(|(cols, rows)| (0, 0, cols, rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_no_gray_cells_and_no_line_behind_words() {
        let (size, mut layer) = ((60, 20), Layer::default());
        layer.paint_with(&Theme::named(""));
        let line = Drawing { lines: vec![((-5.0, 9.5), (90.0, 9.5), 0, 1.0)], dots: vec![((30.0, 9.5), 1.5, 2, 1.0), ((900.0, -40.0), 3.0, 1, 1.0)], ..Drawing::default() };
        let mut canvas = Grid::new(size.0, size.1);
        let mut sent = |drawing: &Drawing, canvas: &Grid| {
            let mut out = Vec::new();
            layer.take(drawing, size, true);
            layer.look_through(canvas);
            layer.place(&[false; 1200], &mut out);
            let text = String::from_utf8_lossy(&out).into_owned();
            (text.matches("a=T").count(), text.matches("a=d").count())
        };
        // Nothing yet, then a line, then nothing again: that is an empty picture and not a picture less.
        let nothing = Drawing::default();
        assert_eq!([sent(&nothing, &canvas), sent(&line, &canvas), sent(&nothing, &canvas), sent(&nothing, &canvas)], [(0, 0), (1, 0), (1, 0), (0, 0)]);
        canvas.cells[9 * 60 + 20].set('x');
        let mut layer = Layer::default();
        layer.look_through(&canvas);
        let rows = Glass::draw(&line, size, COARSE).cut(&layer.clear).unwrap();
        let pixel = |column: usize| rows[(9 * 10 + 5) * (60 * 5 + 1) + 1 + column * 5 + 2];
        assert_eq!([19, 20, 21].map(pixel), [0; 3]);
        assert!(pixel(18) > 0 && pixel(22) > 0 && pixel(30) > LEVELS as u8 * 2);
    }
}
