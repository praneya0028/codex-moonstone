//! What makes the suit alive: it looks where your hand is, flies while Codex works, and rests when nothing happens. And the way its room gets
//! on the terminal: cut out around everything that stands in front of it.

use crate::color::{Color, Theme};
use crate::grid::{Cell, Grid};
use crate::pictures::base64;
use crate::stage;
use crate::world::{self, Area, DOTS, Drawing, FINE, Glass, Kind, PLACES, Paints, View, Wave};

/// The numbers of its pictures in the terminal.
const FIRST_ID: u32 = 0x6d6f_7001;
#[cfg(test)]
pub const IDS: std::ops::Range<u32> = FIRST_ID..FIRST_ID + 1000;
pub const FRAME_MS: i64 = 75;
const START_MS: i64 = 2600;
/// It goes on for a while after you did something.
const AWAKE_MS: i64 = 6000;
const HAND_MS: i64 = 1500;
const HAND_FADES_MS: f32 = 700.0;
const TRAIL_MS: i64 = 1200;
/// Words closer together than this belong together.
pub const GAP: usize = 8;

/// What is going on right now.
pub struct Now {
    pub time: i64,
    pub size: (usize, usize),
    pub shape: f32,
    pub is_busy: bool,
    pub needs_you: bool,
    /// You type, and a letter never waits behind a large picture.
    pub is_typing: bool,
    /// Nobody looks at this window, or something else has the stage.
    pub holds_still: bool,
    pub gauges: [Option<f32>; 2],
    /// Where the room ends, in parts of the window.
    pub middle: (f32, f32),
}

#[derive(Default)]
pub struct Suit {
    pub is_on: bool,
    /// Nothing moves for people who prefer that.
    pub still: bool,
    pub place: usize,
    since: Option<i64>,
    at: i64,
    way: f32,
    clock: f32,
    speed: f32,
    alarm: f32,
    middle: Option<(f32, f32)>,
    look: (f32, f32),
    aim: (f32, f32),
    hand: Option<((f32, f32), i64)>,
    trail: Vec<(f32, f32, i64)>,
    waves: Vec<(Kind, (f32, f32), i64)>,
    awake_until: i64,
    seen: Option<View>,
}

impl Suit {
    pub fn wear(&mut self, name: &str) {
        self.place = PLACES.iter().position(|place| place.name == name).unwrap_or(0);
        self.begin();
    }

    pub fn begin(&mut self) {
        (self.since, self.seen) = (None, None);
        self.waves.clear();
    }

    /// Something else was on the glass.
    pub fn again(&mut self) {
        self.seen = None;
    }

    /// Your hand is in this cell.
    pub fn point(&mut self, (x, y): (usize, usize), size: (usize, usize), is_touch: bool, now: i64) {
        let at = ((x as f32 + 0.5) / size.0 as f32, (y as f32 + 0.5) / size.1 as f32);
        if is_touch {
            self.wave(Kind::Touch, at, now);
        }
        if self.hand.is_none_or(|hand| hand.0 != at) {
            self.trail.push((at.0, at.1, now));
        }
        self.hand = Some((at, now));
        self.aim = (at.0 * 2.0 - 1.0, at.1 * 2.0 - 1.0);
        self.wake(now);
    }

    pub fn wave(&mut self, kind: Kind, at: (f32, f32), now: i64) {
        if self.is_on && !self.still {
            self.waves.retain(|wave| wave.0 != kind || now - wave.2 > 150);
            self.waves.push((kind, at, now));
            self.wake(now);
        }
    }

    fn wake(&mut self, now: i64) {
        self.awake_until = self.awake_until.max(now + AWAKE_MS);
    }

    fn lasts(kind: Kind) -> i64 {
        match kind {
            Kind::Touch => 700,
            Kind::Sent => 1100,
            Kind::Done => 1500,
        }
    }

    /// Whether it still has something to show.
    pub fn is_moving(&self, now: i64) -> bool {
        self.is_on && !self.still && (self.since.is_none() || now < self.awake_until || self.speed > 0.004 || self.waves.iter().any(|wave| now - wave.2 < Self::lasts(wave.0)))
    }

    /// The next drawing, when it is time for one.
    pub fn draw(&mut self, now: &Now) -> Option<Drawing> {
        let time = now.time;
        let is_new = self.seen.as_ref().is_none_or(|seen| seen.size != now.size || seen.place != self.place || seen.shape != now.shape);
        if !is_new && (time - self.at < FRAME_MS || now.is_typing || now.holds_still || !self.is_moving(time) && !now.is_busy) {
            return None;
        }
        let since = *self.since.get_or_insert(time);
        self.wake(since + START_MS);
        let passed = (time - self.at).clamp(0, 120) as f32 / 1000.0;
        self.at = time;
        if now.is_busy {
            self.wake(time);
        }
        let near = |old: f32, new: f32, haste: f32| new + (old - new) * (-passed * haste).exp();
        let start = if self.still { 1.0 } else { ((time - since) as f32 / START_MS as f32).min(1.0) };
        // It arrives at high speed.
        let rush = (1.0 - start).powi(2) * 3.2;
        self.speed = near(
            self.speed,
            if now.is_busy {
                1.0
            } else if time < self.awake_until - AWAKE_MS / 3 {
                0.13
            } else {
                0.0
            },
            2.2,
        );
        self.alarm = near(self.alarm, if now.needs_you { 1.0 } else { 0.0 }, 4.0);
        self.look = (near(self.look.0, self.aim.0, 5.0), near(self.look.1, self.aim.1, 5.0));
        let middle = self.middle.map_or(now.middle, |old| (near(old.0, now.middle.0, 3.0), near(old.1, now.middle.1, 3.0)));
        self.middle = Some(middle);
        if !self.still {
            self.way += passed * (self.speed * 1.9 + rush);
            self.clock += passed;
        }
        self.trail.retain(|spot| time - spot.2 < TRAIL_MS);
        self.waves.retain(|wave| time - wave.2 < Self::lasts(wave.0));
        let hand = self.hand.map_or((0.0, 0.0, 0.0), |(at, seen)| (at.0, at.1, (1.0 - (time - seen - HAND_MS).max(0) as f32 / HAND_FADES_MS).max(0.0)));
        let view = View {
            place: self.place,
            size: now.size,
            shape: now.shape,
            way: self.way,
            clock: self.clock,
            speed: self.speed + rush * 0.4,
            start,
            middle,
            look: self.look,
            hand,
            trail: self.trail.iter().map(|spot| (spot.0, spot.1, (time - spot.2) as f32 / 1000.0)).collect(),
            alarm: self.alarm,
            waves: self.waves.iter().map(|&(kind, at, since)| Wave { at, age: (time - since) as f32 / Self::lasts(kind) as f32, kind }).collect(),
            gauges: now.gauges,
        };
        let drawing = world::drawing(&view);
        self.seen = Some(view);
        Some(drawing)
    }
}

struct Piece {
    area: Area,
    /// Its pixels, or nothing when there is nothing to see.
    pixels: Option<Vec<u8>>,
    /// The terminal has a picture with its number.
    is_there: bool,
}

/// One drawing behind the words of the whole window.
#[derive(Default)]
pub struct Layer {
    glass: Option<Glass>,
    is_fresh: bool,
    /// How much of the room can be seen in every cell.
    clear: Vec<f32>,
    pieces: Vec<Piece>,
    paints: Option<((Color, Color, bool, usize), Paints)>,
    /// Nobody knows whether the terminal still has the pictures.
    pub is_doubted: bool,
}

impl Layer {
    pub fn is_empty(&self) -> bool {
        self.glass.is_none() && self.pieces.is_empty()
    }

    /// Takes a new drawing, for pictures or for dots.
    pub fn take(&mut self, drawing: &Drawing, size: (usize, usize), shape: f32, has_pictures: bool) {
        self.glass = Some(Glass::draw(drawing, size, shape, if has_pictures { FINE } else { DOTS }));
        self.is_fresh = true;
    }

    pub fn paint_with(&mut self, theme: &Theme, place: usize) {
        let key = (theme.palette.aurora[0], theme.palette.aurora[2], theme.light, place);
        if self.paints.as_ref().is_none_or(|paints| paints.0 != key) {
            self.paints = Some((key, Paints::new(theme, place)));
            self.is_fresh = true;
        }
    }

    /// Finds out where the room can be seen. Words keep some air around them, and a panel in front hides everything behind it.
    /// The light around the reactor belongs to the reactor.
    pub fn look_through(&mut self, canvas: &Grid, front: &[Area], reactor: Option<Area>, shape: f32, much: f32, gap: usize) {
        let Grid { cols, rows, .. } = *canvas;
        let mut solid: Vec<bool> = canvas.cells.iter().map(|cell| !cell.is(' ') || cell.width != 1 || !cell.bg.is_none()).collect();
        for &(left, top, wide, tall) in front {
            for y in top..(top + tall).min(rows) {
                solid[y * cols + left.min(cols)..y * cols + (left + wide).min(cols)].fill(true);
            }
        }
        for row in solid.chunks_mut(cols) {
            let words: Vec<usize> = (0..cols).filter(|&x| row[x]).collect();
            for pair in words.windows(2).filter(|pair| pair[1] - pair[0] <= gap) {
                row[pair[0]..pair[1]].fill(true);
            }
            for &x in &words {
                row[x.saturating_sub(1)..(x + 3).min(cols)].fill(true);
            }
        }
        // An empty line in a text belongs to it.
        let words = solid.clone();
        for y in (1..rows.saturating_sub(1)).filter(|_| gap > 2) {
            for x in 0..cols {
                let any = |mut rows: std::ops::Range<usize>| rows.any(|y| words[y * cols + x]);
                if !words[y * cols + x] && any(y.saturating_sub(2)..y) && any(y + 1..(y + 3).min(rows)) {
                    solid[y * cols + x] = true;
                }
            }
        }
        self.clear.clear();
        self.clear.resize(cols * rows, 0.0);
        for y in 0..rows {
            for x in 0..cols {
                if solid[y * cols + x] {
                    continue;
                }
                let is_word = |x: Option<usize>, y: Option<usize>| x.zip(y).is_some_and(|(x, y)| x < cols && y < rows && solid[y * cols + x]);
                let far = (1..=3).find(|&d| is_word(x.checked_sub(d), Some(y)) || is_word(Some(x + d), Some(y))).unwrap_or(4);
                let side = [0.0, 0.3, 0.6, 0.85, 1.0][far];
                let above = if is_word(Some(x), y.checked_sub(1)) || is_word(Some(x), Some(y + 1)) { 0.6 } else { 1.0 };
                let aura = reactor.map_or(1.0, |(left, top, wide, tall)| {
                    let (dx, dy) = (x as f32 + 0.5 - left as f32 - wide as f32 / 2.0, (y as f32 + 0.5 - top as f32 - tall as f32 / 2.0) * shape);
                    let far = (dx * dx + dy * dy).sqrt() / (wide as f32 / 2.0);
                    ((far - 1.3) / 0.6).clamp(0.0, 1.0)
                });
                self.clear[y * cols + x] = f32::min(side, above) * aura * much;
            }
        }
    }

    /// Draws it with dots, straight into the free cells.
    pub fn dot(&self, canvas: &mut Grid, screen: &mut crate::screen::Screen, theme: &Theme) {
        let (Some(glass), Some((_, paints))) = (&self.glass, &self.paints) else { return };
        if glass.size != (canvas.cols, canvas.rows) || self.clear.len() != canvas.cells.len() {
            return;
        }
        for y in 0..canvas.rows {
            for x in 0..canvas.cols {
                let at = y * canvas.cols + x;
                if self.clear[at] <= 0.0 {
                    continue;
                }
                if let Some((dots, hue, light)) = glass.dots((x, y), self.clear[at]) {
                    let [r, g, b] = paints.mix(hue, light * 0.8).map(|value| value as u32);
                    let color = Color::rgb(r << 16 | g << 8 | b);
                    let color = theme.background.map_or(color, |back| back.mix(color, 0.25 + light as f64 * 0.75));
                    let dots: Cell = screen.cells(dots.encode_utf8(&mut [0; 4]))[0];
                    canvas.cells[at] = dots.fg(color);
                }
            }
        }
    }

    /// Cuts the window into parts that leave the other pictures alone. Returns the parts that were there before, when they change.
    pub fn arrange(&mut self, size: (usize, usize), sides: (usize, usize), others: &[Area], out: &mut Vec<u8>) -> Vec<Area> {
        let areas = if self.glass.as_ref().is_some_and(|glass| glass.size == size) { parts(size, sides, others) } else { Vec::new() };
        if areas.iter().eq(self.pieces.iter().map(|piece| &piece.area)) {
            return Vec::new();
        }
        let old = std::mem::take(&mut self.pieces);
        for (i, _) in old.iter().enumerate().skip(areas.len()).filter(|(_, piece)| piece.is_there) {
            remove(i, out);
        }
        self.pieces = areas.into_iter().enumerate().map(|(i, area)| Piece { area, pixels: None, is_there: old.get(i).is_some_and(|piece| piece.is_there) }).collect();
        self.is_doubted = true;
        old.into_iter().map(|piece| piece.area).collect()
    }

    /// Sends the parts that have changed or were wiped. `wiped` tells for every cell whether something was written there.
    pub fn place(&mut self, wiped: &[bool], out: &mut Vec<u8>) {
        let (Some(glass), Some((_, paints))) = (&self.glass, &self.paints) else { return };
        for (i, piece) in self.pieces.iter_mut().enumerate() {
            let (left, top, cols, rows) = piece.area;
            let is_wiped = (top..top + rows).any(|y| (y * glass.size.0 + left..y * glass.size.0 + left + cols).any(|at| wiped[at] && self.clear[at] > 0.0));
            let pixels = glass.cut(piece.area, &self.clear);
            if pixels == piece.pixels && !is_wiped && !self.is_doubted {
                continue;
            }
            // Where nothing is to be seen any more an empty picture takes the place. A picture that is only taken away leaves gray cells behind.
            let empty = || vec![0; (cols * FINE.0 + 1) * rows * FINE.1];
            if let Some(pixels) = pixels.clone().or_else(|| piece.is_there.then(empty)) {
                out.extend_from_slice(format!("\x1b7\x1b[{};{}H", top + 1, left + 1).as_bytes());
                stage::show(FIRST_ID + i as u32, &base64(&paints.png(&pixels, (cols, rows))), cols, rows, out);
                out.extend_from_slice(b"\x1b8");
            }
            piece.is_there |= pixels.is_some();
            piece.pixels = pixels;
        }
        (self.is_fresh, self.is_doubted) = (false, false);
    }

    #[cfg(test)]
    pub fn areas(&self) -> Vec<(u32, Area)> {
        self.pieces.iter().enumerate().filter(|(_, piece)| piece.is_there).map(|(i, piece)| (FIRST_ID + i as u32, piece.area)).collect()
    }

    /// Takes everything away. Returns where it was.
    pub fn leave(&mut self, out: &mut Vec<u8>) -> Vec<Area> {
        for (i, _) in self.pieces.iter().enumerate().filter(|(_, piece)| piece.is_there) {
            remove(i, out);
        }
        self.glass = None;
        std::mem::take(&mut self.pieces).into_iter().map(|piece| piece.area).collect()
    }

    /// The screen went away, and the pictures with it.
    pub fn forget(&mut self) {
        self.pieces.clear();
        self.glass = None;
    }
}

fn remove(i: usize, out: &mut Vec<u8>) {
    out.extend_from_slice(format!("\x1b_Ga=d,d=I,i={},q=2;\x1b\\", FIRST_ID + i as u32).as_bytes());
}

/// Every side has its own parts, so what stands on one of them does not cut the other. Slivers are left out.
fn parts((cols, rows): (usize, usize), (left, right): (usize, usize), others: &[Area]) -> Vec<Area> {
    let mut found = Vec::new();
    for (from, to) in [(0, left), (left, cols.saturating_sub(right)), (cols.saturating_sub(right), cols)] {
        let inside: Vec<Area> =
            others.iter().filter(|area| area.0 < to && area.0 + area.2 > from).map(|&(x, y, wide, tall)| (x.max(from) - from, y, (x + wide).min(to) - x.max(from), tall)).collect();
        if to > from {
            found.extend(around((to - from, rows), &inside).into_iter().filter(|area| area.2 >= 6 && area.3 >= 2).map(|(x, y, wide, tall)| (x + from, y, wide, tall)));
        }
    }
    found
}

/// The window without some areas, in as few parts as easily possible.
fn around((cols, rows): (usize, usize), others: &[Area]) -> Vec<Area> {
    let others: Vec<Area> =
        others.iter().map(|&(x, y, w, h)| (x.min(cols), y.min(rows), w.min(cols - x.min(cols)), h.min(rows - y.min(rows)))).filter(|area| area.2 > 0 && area.3 > 0).collect();
    let mut edges: Vec<usize> = others.iter().flat_map(|area| [area.1, area.1 + area.3]).chain([0, rows]).collect();
    edges.sort_unstable();
    edges.dedup();
    let mut parts: Vec<Area> = Vec::new();
    for pair in edges.windows(2) {
        let (top, low) = (pair[0], pair[1]);
        let mut taken: Vec<(usize, usize)> = others.iter().filter(|area| area.1 < low && area.1 + area.3 > top).map(|area| (area.0, area.0 + area.2)).collect();
        taken.sort_unstable();
        let mut x = 0;
        for (from, to) in taken.into_iter().chain([(cols, cols)]) {
            if from > x {
                // The same columns as in the part above are one part.
                match parts.iter_mut().find(|part| part.0 == x && part.2 == from - x && part.1 + part.3 == top) {
                    Some(part) => part.3 += low - top,
                    None => parts.push((x, top, from - x, low - top)),
                }
            }
            x = x.max(to);
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_other_pictures_alone() {
        let size = (100, 40);
        for others in [vec![], vec![(0, 0, 100, 40)], vec![(30, 10, 40, 20)], vec![(0, 0, 12, 4), (30, 10, 40, 20), (20, 30, 2, 1), (0, 35, 200, 9)]] {
            let mut seen = vec![0; size.0 * size.1];
            for (x, y, w, h) in around(size, &others) {
                for row in y..y + h {
                    seen[row * size.0 + x..row * size.0 + x + w].iter_mut().for_each(|cell| *cell += 1);
                }
            }
            for (i, count) in seen.into_iter().enumerate() {
                let (x, y) = (i % size.0, i / size.0);
                let is_taken = others.iter().any(|&(left, top, w, h)| (left..left + w).contains(&x) && (top..top + h).contains(&y));
                assert_eq!(count, usize::from(!is_taken), "{x} {y}");
            }
        }
    }

    #[test]
    fn leaves_no_gray_cells() {
        let (size, mut layer) = ((60, 20), Layer::default());
        layer.paint_with(&Theme::named(""), 0);
        let mut line = Drawing::default();
        line.line((-0.4, 0.0), (0.4, 0.0), 1.0, 0.5, 0.01);
        let mut sent = |drawing: &Drawing| {
            let mut out = Vec::new();
            layer.take(drawing, size, 2.0, true);
            layer.look_through(&Grid::new(size.0, size.1), &[], None, 2.0, 1.0, GAP);
            layer.arrange(size, (0, 0), &[], &mut out);
            layer.place(&[false; 1200], &mut out);
            let text = String::from_utf8_lossy(&out).into_owned();
            (text.matches("a=T").count(), text.matches("a=d").count())
        };
        // Nothing yet, then a line, then nothing again: that is an empty picture and not a picture less.
        assert_eq!([sent(&Drawing::default()), sent(&line), sent(&Drawing::default()), sent(&Drawing::default())], [(0, 0), (1, 0), (1, 0), (0, 0)]);
    }

    #[test]
    fn rests_when_nothing_happens() {
        let mut suit = Suit { is_on: true, ..Suit::default() };
        let mut now =
            Now { time: 1_000_000, size: (120, 40), shape: 2.0, is_busy: false, needs_you: false, is_typing: false, holds_still: false, gauges: [None; 2], middle: (0.5, 0.5) };
        let mut draw = |suit: &mut Suit, for_ms: i64, change: fn(&mut Now)| {
            change(&mut now);
            let end = now.time + for_ms;
            let mut count = 0;
            while now.time < end {
                now.time += 33;
                count += usize::from(suit.draw(&now).is_some());
            }
            count
        };
        assert!(draw(&mut suit, 2600, |_| {}) > 24);
        draw(&mut suit, 12_000, |_| {});
        assert_eq!(draw(&mut suit, 5000, |_| {}), 0);
        // Work wakes it up. A window nobody looks at and your typing hold it still.
        assert!(draw(&mut suit, 1000, |now| now.is_busy = true) > 10);
        assert_eq!(draw(&mut suit, 1000, |now| now.is_typing = true), 0);
        assert_eq!(draw(&mut suit, 1000, |now| (now.is_typing, now.holds_still) = (false, true)), 0);
        assert!(draw(&mut suit, 1000, |now| now.size = (130, 40)) == 1);
    }
}
