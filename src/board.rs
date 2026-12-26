//! A game of chess on the right side, for the time while Codex works. You play with the mouse, so no key is taken from Codex. Your
//! opponent thinks on this computer, in a thread that gives way to everything else.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

use crate::chess::{self, BISHOP, End, Game, KNIGHT, LEVELS, Move, QUEEN, ROOK};
use crate::color::{Color, Theme};
use crate::grid::*;
use crate::motion::Motion;
use crate::pieces::{DANGER, DARK, LIGHT, MOVED, Mark, Scene, Set};
use crate::screen::Screen;
use crate::sidebar::build_up;

type Area = (usize, usize, usize, usize);

/// Rows of a square, columns of the side and columns that Codex keeps at least, as long as you have not chosen a width.
const SIZES: [(usize, usize, usize); 2] = [(3, 56, 104), (2, 40, 78)];
/// Rows of the largest square. It is twice as many columns wide.
const LARGEST: usize = 9;
/// Columns and rows around the board.
const AROUND: (usize, usize) = (8, 9);
const FLIES_MS: i64 = 190;
/// It never answers faster than this, so you see what it does.
const THINKS_MS: i64 = 420;
const LEAVES: usize = 5;
const FIGURES: [char; 7] = [' ', '♟', '♞', '♝', '♜', '♛', '♚'];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Button {
    New,
    Back,
    Turn,
    Level,
    Becomes(i8),
}

struct Thought {
    answer: Receiver<Option<Move>>,
    stop: Arc<AtomicBool>,
    since: i64,
}

#[derive(Default)]
pub struct Board {
    pub is_on: bool,
    game: Game,
    pub level: usize,
    /// You play the dark pieces.
    is_dark: bool,
    held: Option<u8>,
    /// A pawn of yours has arrived, and you choose what it becomes.
    becomes: Option<Move>,
    thought: Option<Thought>,
    /// Your opponent waits with an answer until your own piece stands.
    ready: Option<Move>,
    flying: Option<(Move, i64)>,
    pub since: Option<i64>,
    /// Where the squares are, and what can be clicked besides them.
    place: Option<(usize, usize, usize, usize)>,
    buttons: Vec<(Area, Button)>,
    set: Set,
    /// The pieces are being drawn.
    is_waiting: bool,
    /// Counts everything that changes the picture.
    pub version: u32,
}

/// What stands around the board.
pub struct Around<'a> {
    pub theme: &'a Theme,
    pub left: usize,
    pub name: &'a str,
    pub is_busy: bool,
    pub needs_you: bool,
    pub has_pictures: bool,
}

/// Rows of the largest square that fits in a side of this size.
fn square(width: usize, rows: usize) -> Option<usize> {
    (SIZES[SIZES.len() - 1].0..=LARGEST).rev().find(|tall| width >= tall * 16 + AROUND.0 && rows >= tall * 8 + AROUND.1)
}

/// Columns for the board in a window of this size.
pub fn width(cols: usize, rows: usize) -> usize {
    SIZES.iter().find(|size| rows >= size.0 * 8 + AROUND.1 && cols >= size.1 + size.2).map_or(0, |size| size.1)
}

/// The smallest window it fits in.
pub fn least() -> (usize, usize) {
    let (tall, wide, keeps) = SIZES[SIZES.len() - 1];
    (wide + keeps, tall * 8 + AROUND.1)
}

impl Board {
    pub fn open(&mut self) {
        (self.is_on, self.since) = (true, None);
    }

    pub fn close(&mut self) {
        self.stop();
        (self.is_on, self.held, self.place) = (false, None, None);
        self.buttons.clear();
    }

    fn stop(&mut self) {
        if let Some(thought) = self.thought.take() {
            thought.stop.store(true, Ordering::Relaxed);
        }
        self.ready = None;
    }

    fn is_your_turn(&self) -> bool {
        self.game.board.is_white != self.is_dark
    }

    fn change(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    pub fn is_moving(&self, now: i64) -> bool {
        self.is_on
            && (self.is_waiting
                || self.thought.is_some()
                || self.ready.is_some()
                || self.flying.is_some_and(|(_, since)| now - since < FLIES_MS + 60)
                || crate::sidebar::is_building(self.since, now))
    }

    fn play(&mut self, step: Move, now: i64) {
        if self.game.play(step) {
            (self.flying, self.held, self.becomes) = (Some((step, now)), None, None);
            self.change();
        }
    }

    /// Lets your opponent think, and does what it has found.
    fn follow(&mut self, still: bool, now: i64) {
        if self.is_your_turn() || self.game.end().is_some() {
            return;
        }
        if let Some(thought) = &self.thought {
            let Ok(step) = thought.answer.try_recv() else { return };
            let since = thought.since;
            self.ready = step;
            if step.is_none() || now - since < THINKS_MS {
                self.thought = step.map(|step| {
                    let (send, answer) = channel();
                    let _ = send.send(Some(step));
                    Thought { answer, stop: Arc::default(), since }
                });
                self.ready = None;
                return;
            }
            self.thought = None;
        }
        if let Some(step) = self.ready.take() {
            self.play(step, if still { now - FLIES_MS } else { now });
            return;
        }
        let (send, answer) = channel();
        let (game, level, stop) = (self.game.clone(), self.level, Arc::new(AtomicBool::new(false)));
        self.thought = Some(Thought { answer, stop: stop.clone(), since: now });
        let luck = now as u64;
        std::thread::spawn(move || {
            step_back();
            let _ = send.send(chess::think(&game, level, stop, luck));
        });
    }

    /// A click on the side. Returns the level when you changed it.
    pub fn click(&mut self, (x, y): (usize, usize), now: i64) -> Option<usize> {
        let button = self.buttons.iter().find(|((left, top, cols, rows), _)| (*left..left + cols).contains(&x) && (*top..top + rows).contains(&y)).map(|button| button.1);
        match button {
            Some(Button::New) => {
                self.stop();
                (self.game, self.held, self.becomes, self.flying) = (Game::default(), None, None, None);
                self.change();
            }
            Some(Button::Back) => {
                self.stop();
                self.game.take_back();
                // Back to where it was your move.
                if !self.is_your_turn() {
                    self.game.take_back();
                }
                (self.held, self.becomes, self.flying) = (None, None, None);
                self.change();
            }
            Some(Button::Turn) => {
                self.stop();
                (self.is_dark, self.held, self.becomes) = (!self.is_dark, None, None);
                self.change();
            }
            Some(Button::Level) => {
                self.level = (self.level + 1) % LEVELS.len();
                return Some(self.level);
            }
            Some(Button::Becomes(piece)) => {
                if let Some(step) = self.becomes {
                    self.play(Move { becomes: piece, ..step }, now);
                }
            }
            None => self.touch((x, y), now),
        }
        None
    }

    fn touch(&mut self, (x, y): (usize, usize), now: i64) {
        let Some((left, top, wide, tall)) = self.place else { return };
        if x < left || y < top || x >= left + wide * 8 || y >= top + tall * 8 || !self.is_your_turn() || self.game.end().is_some() {
            return;
        }
        let seen = (y - top) / tall * 8 + (x - left) / wide;
        let at = self.turned(seen) as u8;
        self.becomes = None;
        let steps: Vec<Move> = self.game.board.moves().into_iter().filter(|step| Some(step.from) == self.held && step.to == at).collect();
        match steps[..] {
            [] => {
                let own = self.game.board.cells[at as usize] * if self.is_dark { -1 } else { 1 };
                self.held = if own > 0 && self.held != Some(at) { Some(at) } else { None };
            }
            [step] => self.play(step, now),
            [step, ..] => self.becomes = Some(step),
        }
        self.change();
    }

    /// The square at this place, or the place of this square: you always sit at the bottom.
    fn turned(&self, at: usize) -> usize {
        if self.is_dark { 63 - at } else { at }
    }

    fn scene(&self, now: i64, still: bool) -> Scene {
        let board = &self.game.board;
        let mut scene = Scene { cells: [0; 64], marks: [Mark::default(); 64], flying: None };
        for (at, &piece) in board.cells.iter().enumerate() {
            scene.cells[self.turned(at)] = piece;
        }
        if let Some(step) = self.game.played.last() {
            [step.from, step.to].into_iter().for_each(|at| scene.marks[self.turned(at as usize)].is_moved = true);
        }
        if let Some(held) = self.held {
            scene.marks[self.turned(held as usize)].is_moved = true;
            for step in board.moves().into_iter().filter(|step| step.from == held) {
                scene.marks[self.turned(step.to as usize)].is_goal = true;
            }
        }
        if board.is_check() {
            let king = if board.is_white { chess::KING } else { -chess::KING };
            (0..64).filter(|at| board.cells[*at] == king).for_each(|at| scene.marks[self.turned(at)].is_danger = true);
        }
        if let Some((step, since)) = self.flying.filter(|(_, since)| !still && now - since < FLIES_MS) {
            let t = 1.0 - (1.0 - (now - since).max(0) as f32 / FLIES_MS as f32).powi(3);
            let (from, to) = (self.turned(step.from as usize), self.turned(step.to as usize));
            let piece = std::mem::take(&mut scene.cells[to]);
            let at = |a: usize, b: usize| a as f32 + (b as f32 - a as f32) * t;
            scene.flying = Some((piece, at(from % 8, to % 8), at(from / 8, to / 8)));
        }
        scene
    }

    /// The picture for the terminal, once the pieces are drawn.
    pub fn picture(&mut self, size: (usize, usize), now: i64, still: bool) -> Option<Vec<u8>> {
        self.is_waiting = !self.set.is_ready(size);
        (!self.is_waiting).then(|| self.set.draw(&self.scene(now, still), size))
    }

    /// Draws the side from this column on. Returns the place for the picture and whether it is another one than before.
    pub fn paint(&mut self, canvas: &mut Grid, screen: &mut Screen, motion: &mut Motion, around: &Around) -> Option<Area> {
        let Around { theme, left, .. } = *around;
        let Grid { cols, rows, .. } = *canvas;
        let palette = &theme.palette;
        let now = motion.now;
        self.follow(motion.still, now);
        if self.flying.is_some_and(|(_, since)| now - since < FLIES_MS + 60) {
            self.change();
        }
        let old = self.place.take();
        self.buttons.clear();
        // For a moment the window can already have another size than what was planned for it.
        let all = cols - left;
        let tall = square(all, rows)?;
        let wide = tall * 2;
        let edge = theme.background.map_or(palette.rule, |back| back.mix(palette.rule, 0.6));
        for y in 0..rows {
            let middle = 1.0 - (y as f64 / rows as f64 - 0.35).abs() * 1.5;
            canvas.cells[y * cols + left..(y + 1) * cols].fill(Cell::default());
            canvas.cells[y * cols + left] = Cell::of('│').fg(theme.background.map_or(edge, |back| back.mix(edge, middle.clamp(0.0, 1.0))));
        }
        let (from, to) = (left + LEAVES, left + all - 3);
        let mut put = |x: usize, y: usize, text: &str, style: Cell| -> usize {
            let cells: Vec<Cell> = screen.cells(text).into_iter().map(|cell| Cell { fg: style.fg, bg: style.bg, at: style.at, ..cell }).collect();
            if y < rows && x < to {
                let count = cells.len().min(to - x);
                canvas.cells[y * cols + x..y * cols + x + count].copy_from_slice(&cells[..count]);
            }
            cells.len()
        };
        let (quiet, plain, link) = (Cell::default().fg(palette.soft), Cell::default(), Cell::default().fg(palette.menu));
        // What Codex does stays in sight.
        let clock = |ms: i64| format!("{}:{:02}", ms / 60_000, ms / 1000 % 60);
        let (label, color) = match () {
            _ if around.needs_you => ("CODEX NEEDS YOU".into(), palette.bad),
            _ if around.is_busy => (format!("CODEX AT WORK {}", clock(motion.since().map_or(0, |since| now - since))), palette.menu),
            _ => ("CODEX IS READY".into(), palette.good),
        };
        put(from, 1, "CHESS", plain.at(BOLD));
        put(to - 1, 1, "×", quiet);
        let at = to.saturating_sub(label.chars().count() + 3);
        for x in from + 6..at.saturating_sub(1) {
            let near = if around.is_busy || around.needs_you { motion.sweep((x - from) as f64 / (at - from).max(1) as f64) } else { 0.0 };
            put(x, 1, "─", Cell::default().fg(palette.rule.mix(theme.glow(x as f64 / 50.0), near)));
        }
        put(at, 1, &label, Cell::default().fg(color).at(BOLD));
        // The board stands in the middle of its side.
        let from = from + (all - AROUND.0 - wide * 8) / 2;

        // In a low window everything moves together.
        let roomy = rows >= tall * 8 + 15;
        let top = if roomy { 5 } else { 4 };
        let taken = self.game.taken();
        let worth = |pieces: &[i8]| pieces.iter().map(|piece| [0, 1, 3, 3, 5, 9, 0][*piece as usize]).sum::<i32>();
        let ahead = worth(&taken[1]) - worth(&taken[0]);
        let figures = |side: usize| {
            let ahead = if side == 1 { ahead } else { -ahead };
            taken[side].iter().map(|piece| FIGURES[*piece as usize]).chain(if ahead > 0 { format!("  +{ahead}") } else { String::new() }.chars()).collect::<String>()
        };
        let (own, other) = (usize::from(!self.is_dark), usize::from(self.is_dark));
        let end = self.game.end();
        let is_thinking = end.is_none() && !self.is_your_turn();
        let bottom = top + tall * 8;
        put(from, top - 1, around.name, plain.at(BOLD));
        let count = put(from + around.name.chars().count() + 2, top - 1, &figures(other), quiet);
        if is_thinking {
            put(from + around.name.chars().count() + 2 + count + if count > 0 { 2 } else { 0 }, top - 1, "thinks…", Cell::default().fg(motion.shimmer(theme, 0)));
        }
        put(from, bottom + 1, "You", plain.at(BOLD));
        put(from + 5, bottom + 1, &figures(own), quiet);
        for i in 0..8 {
            let rank = if self.is_dark { i + 1 } else { 8 - i };
            put(from - 2, top + i * tall + (tall - 1) / 2, &rank.to_string(), quiet);
            let file = (b'a' + if self.is_dark { 7 - i } else { i } as u8) as char;
            put(from + i * wide + (wide - 1) / 2, bottom, &file.to_string(), quiet);
        }

        let mut y = bottom + if roomy { 3 } else { 2 };
        if let Some(step) = self.becomes {
            let mut x = from + put(from, y, "It becomes a", plain) + 1;
            for (name, piece) in [("queen", QUEEN), ("rook", ROOK), ("bishop", BISHOP), ("knight", KNIGHT)] {
                let count = put(x, y, name, link.at(BOLD));
                self.buttons.push(((x, y, count, 1), Button::Becomes(piece)));
                x += count + 2;
            }
            debug_assert!(step.becomes != 0);
        } else {
            let (text, color) = match end {
                Some(End::Mate) if self.is_your_turn() => (format!("Checkmate. {} wins", around.name), palette.bad),
                Some(End::Mate) => ("Checkmate. You win!".into(), palette.good),
                Some(End::Stalemate) => ("A draw, nobody can move".into(), palette.menu),
                Some(End::Repetition) => ("A draw, the same for the third time".into(), palette.menu),
                Some(End::FiftyMoves) => ("A draw after fifty quiet moves".into(), palette.menu),
                Some(End::NotEnough) => ("A draw, nobody can win any more".into(), palette.menu),
                None if self.game.board.is_check() && self.is_your_turn() => ("Check! Your move".into(), palette.bad),
                None if self.is_your_turn() => ("Your move".into(), palette.good),
                None => (format!("{} thinks", around.name), palette.soft),
            };
            put(from, y, &text, Cell::default().fg(color).at(BOLD));
        }
        y += 1;
        // `12. Nf3 Nc6  13. Bb5`, as many as there is room for.
        let moves = self.game.written(12);
        let first = self.game.played.len() - moves.len();
        let mut line = String::new();
        for (i, name) in moves.iter().enumerate().skip(first % 2) {
            let number = (first + i) / 2 + 1;
            line += &if (first + i).is_multiple_of(2) { format!("{number}. {name} ") } else { format!("{name}  ") };
        }
        while line.trim_end().chars().count() > wide * 8 {
            line = line.split_once("  ").map_or(String::new(), |(_, rest)| rest.into());
        }
        put(from, y, line.trim_end(), quiet);
        y += if roomy { 2 } else { 1 };
        let mut x = from;
        let names = if wide > 4 { ["new game", "take back", "turn"] } else { ["new", "back", "turn"] };
        for (name, button) in names.into_iter().zip([Button::New, Button::Back, Button::Turn]) {
            let count = put(x, y, name, link);
            self.buttons.push(((x, y, count, 1), button));
            x += count + if wide > 4 { 4 } else { 2 };
        }
        let level = format!("level {}/{}", self.level + 1, LEVELS.len());
        let count = put(x, y, &level, link);
        self.buttons.push(((x, y, count, 1), Button::Level));

        // The same board in letters. It is all there is without pictures, and below the picture it is there when that gets lost.
        let scene = self.scene(now, true);
        for row in 0..tall * 8 {
            for column in 0..wide * 8 {
                let at = row / tall * 8 + column / wide;
                let mark = scene.marks[at];
                let mut back = Color::rgb(if (at / 8 + at % 8).is_multiple_of(2) { LIGHT } else { DARK });
                if mark.is_moved {
                    back = back.mix(Color::rgb(MOVED), 0.5);
                }
                if mark.is_danger {
                    back = back.mix(Color::rgb(DANGER), 0.6);
                }
                let piece = scene.cells[at];
                let is_middle = row % tall == (tall - 1) / 2 && column % wide == (wide - 1) / 2;
                let ink = Color::rgb(if piece > 0 { 0xffffff } else { 0x23211f });
                let mut cell = Cell::default().bg(if mark.is_goal && piece != 0 { back.mix(Color::rgb(0), 0.22) } else { back }).fg(ink).at(BOLD);
                if is_middle && (piece != 0 || mark.is_goal) {
                    cell.set(if piece == 0 { '•' } else { FIGURES[piece.unsigned_abs() as usize] });
                    if piece == 0 {
                        cell.fg = back.mix(Color::rgb(0), 0.35);
                    }
                }
                canvas.cells[(top + row) * cols + from + column] = cell;
            }
        }
        self.place = Some((from, top, wide, tall));
        if self.place != old {
            self.change();
        }
        let since = *self.since.get_or_insert(now);
        let head = build_up(canvas, theme, motion, since, left..cols);
        let is_there = motion.still || head >= bottom as f64;
        (around.has_pictures && is_there).then_some((from, top, wide * 8, tall * 8))
    }
}

/// Everything else on this computer comes first.
fn step_back() {
    #[cfg(target_os = "macos")]
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
    #[cfg(target_os = "linux")]
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS as _, libc::syscall(libc::SYS_gettid) as libc::id_t, 10);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Table {
        board: Board,
        canvas: Grid,
        screen: Screen,
        motion: Motion,
    }

    impl Table {
        fn new(cols: usize, rows: usize) -> Table {
            let mut table = Table { board: Board { level: 0, ..Board::default() }, canvas: Grid::new(cols, rows), screen: Screen::new(cols, rows), motion: Motion::default() };
            table.motion.still = true;
            table.board.open();
            table.paint();
            table
        }

        fn paint(&mut self) -> String {
            self.motion.tick(self.motion.now + 33);
            let (cols, rows) = (self.canvas.cols, self.canvas.rows);
            let theme = Theme::named("");
            let around = Around { theme: &theme, left: cols - width(cols, rows), name: "Rock", is_busy: false, needs_you: false, has_pictures: false };
            self.board.paint(&mut self.canvas, &mut self.screen, &mut self.motion, &around);
            (0..rows).map(|y| self.canvas.row(y).iter().map(Cell::column).collect::<String>() + "\n").collect()
        }

        fn square(&mut self, name: &str) {
            let (left, top, wide, tall) = self.board.place.unwrap();
            let (file, rank) = (name.as_bytes()[0] - b'a', b'8' - name.as_bytes()[1]);
            let at = self.board.turned(rank as usize * 8 + file as usize);
            self.board.click((left + at % 8 * wide + 1, top + at / 8 * tall), self.motion.now);
        }

        fn press(&mut self, button: Button) {
            let area = self.board.buttons.iter().find(|known| known.1 == button).unwrap().0;
            self.board.click((area.0, area.1), self.motion.now);
        }

        fn wait(&mut self) {
            for _ in 0..3000 {
                self.paint();
                if self.board.is_your_turn() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            panic!("no answer");
        }
    }

    #[test]
    fn plays_with_the_mouse() {
        for (cols, rows) in [(200, 50), (118, 25)] {
            let mut table = Table::new(cols, rows);
            // Not your piece, a move that does not exist, and then a real one.
            for name in ["e7", "e5", "e2", "e5", "e2", "e4"] {
                table.square(name);
            }
            assert_eq!(table.board.game.played.len(), 1, "{cols}x{rows}");
            table.wait();
            assert!(table.board.game.played.len() == 2 && table.paint().contains("1. e4"));
            table.press(Button::Back);
            assert!(table.board.game.played.is_empty());
            // With the dark pieces your opponent begins, and you sit at the bottom again.
            table.paint();
            table.press(Button::Turn);
            table.wait();
            assert_eq!(table.board.game.played.len(), 1);
            assert_eq!(table.board.scene(0, true).cells[63], -ROOK);
            table.paint();
            table.press(Button::Level);
            table.press(Button::New);
            assert!(table.board.level == 1 && table.board.game.played.is_empty());
            table.board.close();
            assert!(!table.board.is_moving(0) && table.board.thought.is_none());
        }
    }

    #[test]
    fn a_pawn_can_become_anything() {
        let mut table = Table::new(200, 50);
        for name in ["h2h4", "g7g5", "h4g5", "h7h6", "g5h6", "g8f6", "h6h7", "f6g4"] {
            let square = |name: &str| name.as_bytes()[0] - b'a' + (b'8' - name.as_bytes()[1]) * 8;
            assert!(table.board.game.play(Move { from: square(&name[..2]), to: square(&name[2..]), becomes: 0 }));
        }
        table.square("h7");
        table.square("g8");
        assert!(table.board.becomes.is_none());
        table.square("h7");
        table.board.game.board.cells[7] = 0;
        table.square("h8");
        assert!(table.board.becomes.is_some() && table.paint().contains("queen"));
        table.press(Button::Becomes(KNIGHT));
        assert_eq!((table.board.game.board.cells[7], table.board.game.written(1)[0].as_str()), (KNIGHT, "h8=N"));
    }

    #[test]
    fn fits_or_stays_away() {
        for cols in (1..260).step_by(7) {
            for rows in 1..60 {
                let mut table = Table::new(cols, rows);
                let text = table.paint();
                assert_eq!(width(cols, rows) > 0, text.contains("Your move") && text.contains("level 1/5"), "{cols}x{rows}\n{text}");
            }
        }
        assert!(width(least().0, least().1) > 0 && width(least().0 - 1, least().1) == 0);
    }
}
