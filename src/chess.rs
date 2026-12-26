//! Chess: the rules, and somebody to play against. All of it runs on your computer, no model is asked and nothing is sent.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Kinds of pieces. White ones are positive, black ones negative.
pub const PAWN: i8 = 1;
pub const KNIGHT: i8 = 2;
pub const BISHOP: i8 = 3;
pub const ROOK: i8 = 4;
pub const QUEEN: i8 = 5;
pub const KING: i8 = 6;

const MATE: i32 = 30_000;
const WORTH: [i32; 7] = [0, 100, 320, 330, 500, 950, 0];
const KNIGHTS: [(i32, i32); 8] = [(1, 2), (2, 1), (-1, 2), (-2, 1), (1, -2), (2, -1), (-1, -2), (-2, -1)];
const LINES: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];
const TABLE: usize = 1 << 17;

/// A move from one square to another. Squares count from a8 along the rows to h1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Move {
    pub from: u8,
    pub to: u8,
    /// What a pawn becomes at the other end.
    pub becomes: i8,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Board {
    pub cells: [i8; 64],
    pub is_white: bool,
    /// White short, white long, black short, black long.
    castles: [bool; 4],
    /// The square a pawn has just jumped over.
    jumped: Option<u8>,
    /// Half moves since something was taken or a pawn moved.
    quiet: u16,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End {
    Mate,
    Stalemate,
    Repetition,
    FiftyMoves,
    NotEnough,
}

impl Default for Board {
    fn default() -> Board {
        let back = [ROOK, KNIGHT, BISHOP, QUEEN, KING, BISHOP, KNIGHT, ROOK];
        let mut cells = [0; 64];
        for (x, piece) in back.into_iter().enumerate() {
            (cells[x], cells[8 + x], cells[48 + x], cells[56 + x]) = (-piece, -PAWN, PAWN, piece);
        }
        Board { cells, is_white: true, castles: [true; 4], jumped: None, quiet: 0 }
    }
}

fn step(at: u8, (dx, dy): (i32, i32)) -> Option<u8> {
    let (x, y) = (at as i32 % 8 + dx, at as i32 / 8 + dy);
    ((0..8).contains(&x) && (0..8).contains(&y)).then_some((y * 8 + x) as u8)
}

pub fn name(at: u8) -> String {
    format!("{}{}", (b'a' + at % 8) as char, 8 - at / 8)
}

impl Board {
    fn side(&self) -> i8 {
        if self.is_white { 1 } else { -1 }
    }

    fn king(&self, side: i8) -> Option<u8> {
        self.cells.iter().position(|&cell| cell == KING * side).map(|at| at as u8)
    }

    /// Whether a piece of this side could take something on this square.
    fn is_hit(&self, at: u8, by: i8) -> bool {
        let is = |at: Option<u8>, kind: i8| at.is_some_and(|at| self.cells[at as usize] == kind * by);
        // White pawns come from below.
        if [-1, 1].into_iter().any(|dx| is(step(at, (dx, by as i32)), PAWN)) || KNIGHTS.into_iter().any(|way| is(step(at, way), KNIGHT)) {
            return true;
        }
        LINES.into_iter().enumerate().any(|(i, way)| {
            let mut here = at;
            for far in 0..8 {
                let Some(next) = step(here, way) else { return false };
                here = next;
                let piece = self.cells[here as usize] * by;
                if piece != 0 {
                    return piece == QUEEN || piece == if i < 4 { ROOK } else { BISHOP } || (piece == KING && far == 0);
                }
            }
            false
        })
    }

    pub fn is_check(&self) -> bool {
        self.king(self.side()).is_some_and(|king| self.is_hit(king, -self.side()))
    }

    fn ideas(&self, only_takes: bool) -> Vec<Move> {
        let side = self.side();
        let mut found = Vec::with_capacity(48);
        for from in 0..64u8 {
            let kind = self.cells[from as usize] * side;
            if kind <= 0 {
                continue;
            }
            let mut add = |to: u8, becomes: i8| found.push(Move { from, to, becomes });
            match kind {
                PAWN => {
                    let ahead = -(side as i32);
                    let is_last = |to: u8| !(8..56).contains(&to);
                    let mut pawn = |to: u8| {
                        if is_last(to) {
                            [QUEEN, KNIGHT, ROOK, BISHOP].into_iter().for_each(|piece| add(to, piece));
                        } else {
                            add(to, 0);
                        }
                    };
                    if let Some(to) = step(from, (0, ahead)).filter(|to| self.cells[*to as usize] == 0) {
                        if !only_takes || is_last(to) {
                            pawn(to);
                        }
                        let is_home = from / 8 == if side > 0 { 6 } else { 1 };
                        if let Some(to) = step(to, (0, ahead)).filter(|to| is_home && !only_takes && self.cells[*to as usize] == 0) {
                            pawn(to);
                        }
                    }
                    for to in [-1, 1].into_iter().filter_map(|dx| step(from, (dx, ahead))) {
                        if self.cells[to as usize] * side < 0 || self.jumped == Some(to) {
                            pawn(to);
                        }
                    }
                }
                KNIGHT | KING => {
                    for to in (if kind == KNIGHT { KNIGHTS } else { LINES }).into_iter().filter_map(|way| step(from, way)) {
                        let there = self.cells[to as usize] * side;
                        if there < 0 || there == 0 && !only_takes {
                            add(to, 0);
                        }
                    }
                    if kind == KING && !only_takes {
                        let own = if side > 0 { 0 } else { 2 };
                        let free = |cells: &[u8]| cells.iter().all(|at| self.cells[*at as usize] == 0);
                        let safe = |cells: &[u8]| cells.iter().all(|at| !self.is_hit(*at, -side));
                        if self.castles[own] && free(&[from + 1, from + 2]) && safe(&[from, from + 1, from + 2]) {
                            add(from + 2, 0);
                        }
                        if self.castles[own + 1] && free(&[from - 1, from - 2, from - 3]) && safe(&[from, from - 1, from - 2]) {
                            add(from - 2, 0);
                        }
                    }
                }
                _ => {
                    let ways = match kind {
                        ROOK => &LINES[..4],
                        BISHOP => &LINES[4..],
                        _ => &LINES[..],
                    };
                    for &way in ways {
                        let mut here = from;
                        while let Some(to) = step(here, way) {
                            let there = self.cells[to as usize] * side;
                            if there < 0 || there == 0 && !only_takes {
                                add(to, 0);
                            }
                            if there != 0 {
                                break;
                            }
                            here = to;
                        }
                    }
                }
            }
        }
        found
    }

    /// The board after a move. The move has to be one of `ideas`.
    pub fn after(&self, step: Move) -> Board {
        let side = self.side();
        let mut next = self.clone();
        let (from, to) = (step.from as usize, step.to as usize);
        let piece = self.cells[from];
        let is_pawn = piece * side == PAWN;
        next.quiet = if is_pawn || self.cells[to] != 0 { 0 } else { self.quiet + 1 };
        next.cells[from] = 0;
        next.cells[to] = if step.becomes != 0 { step.becomes * side } else { piece };
        if is_pawn && self.jumped == Some(step.to) {
            next.cells[(step.to as i32 + 8 * side as i32) as usize] = 0;
        }
        next.jumped = (is_pawn && from.abs_diff(to) == 16).then_some(((from + to) / 2) as u8);
        if piece * side == KING && from.abs_diff(to) == 2 {
            let (rook, place) = if to > from { (from + 3, from + 1) } else { (from - 4, from - 1) };
            next.cells[place] = std::mem::take(&mut next.cells[rook]);
        }
        // A king or rook that has moved, or a rook that is gone, ends it.
        for (at, castles) in [(60, &[0, 1][..]), (63, &[0]), (56, &[1]), (4, &[2, 3]), (7, &[2]), (0, &[3])] {
            if from == at || to == at {
                castles.iter().for_each(|&i| next.castles[i] = false);
            }
        }
        next.is_white = !self.is_white;
        next
    }

    fn is_legal(&self, next: &Board) -> bool {
        next.king(self.side()).is_some_and(|king| !next.is_hit(king, -self.side()))
    }

    pub fn moves(&self) -> Vec<Move> {
        self.ideas(false).into_iter().filter(|step| self.is_legal(&self.after(*step))).collect()
    }

    fn sum(&self) -> u64 {
        // The same position has the same number, and others nearly never.
        let mut sum = 0xcbf2_9ce4_8422_2325u64;
        let mut add = |value: u64| sum = (sum ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
        for row in self.cells.chunks(8) {
            add(row.iter().fold(0, |sum, cell| sum << 8 | *cell as u8 as u64));
        }
        add(self.castles.iter().fold(self.is_white as u64, |sum, castle| sum << 1 | *castle as u64) << 8 | self.jumped.map_or(64, u64::from));
        sum
    }

    /// How good it is for the side to move, in hundredths of a pawn.
    fn worth(&self) -> i32 {
        let heavy: i32 = self.cells.iter().map(|cell| [0, 0, 1, 1, 2, 4, 0][cell.unsigned_abs() as usize]).sum();
        let (mut sum, mut bishops, mut pawns) = (0, [0; 2], [[0i32; 8]; 2]);
        for (at, &cell) in self.cells.iter().enumerate().filter(|(_, cell)| cell.unsigned_abs() as i8 == PAWN) {
            pawns[usize::from(cell < 0)][at % 8] += 1;
        }
        for (at, &cell) in self.cells.iter().enumerate().filter(|(_, cell)| **cell != 0) {
            let (side, kind) = (cell.signum() as i32, cell.abs());
            let own = usize::from(side < 0);
            // Seen from its own side, zero is the first row.
            let (x, y) = (at as i32 % 8, if side > 0 { 7 - at as i32 / 8 } else { at as i32 / 8 });
            let middle = 6 - (2 * x - 7).abs().max((2 * y - 7).abs());
            let place = match kind {
                PAWN => {
                    let file = x as usize;
                    let is_alone = (file == 0 || pawns[own][file - 1] == 0) && (file == 7 || pawns[own][file + 1] == 0);
                    let is_free = (file.saturating_sub(1)..=(file + 1).min(7)).all(|file| pawns[1 - own][file] == 0);
                    [0, 0, 2, 8, 18, 38, 70, 0][y as usize] + if (3..=4).contains(&x) && y >= 3 { 14 } else { 0 }
                        - 12 * (pawns[own][file] - 1).max(0)
                        - if is_alone { 12 } else { 0 }
                        + if is_free { y * y * 2 } else { 0 }
                }
                KNIGHT => middle * 9 - if y == 0 { 14 } else { 0 },
                BISHOP => {
                    bishops[own] += 1;
                    middle * 5 - if y == 0 { 12 } else { 0 }
                }
                ROOK => (if y == 6 { 22 } else { 0 }) + if pawns[own][x as usize] == 0 { 18 } else { 0 },
                QUEEN => middle * 2,
                // At first the king hides behind his pawns, in the end he comes to the middle.
                KING if heavy > 8 => (if y == 0 { 20 } else { -30 * y }) + if x <= 2 || x >= 6 { 26 } else { 0 },
                _ => middle * 10,
            };
            sum += side * (WORTH[kind as usize] + place);
        }
        sum += 32 * (i32::from(bishops[0] > 1) - i32::from(bishops[1] > 1));
        self.side() as i32 * sum + 10
    }

    fn is_enough(&self) -> bool {
        let left: Vec<i8> = self.cells.iter().map(|cell| cell.abs()).filter(|kind| *kind != 0 && *kind != KING).collect();
        left.len() > 1 || left.first().is_some_and(|kind| *kind != KNIGHT && *kind != BISHOP)
    }
}

/// A game with everything that was played.
#[derive(Clone, Default)]
pub struct Game {
    pub board: Board,
    pub played: Vec<Move>,
    before: Vec<Board>,
}

impl Game {
    pub fn play(&mut self, step: Move) -> bool {
        if self.end().is_some() || !self.board.moves().contains(&step) {
            return false;
        }
        let next = self.board.after(step);
        self.before.push(std::mem::replace(&mut self.board, next));
        self.played.push(step);
        true
    }

    pub fn take_back(&mut self) -> bool {
        match self.before.pop() {
            Some(board) => {
                self.board = board;
                self.played.pop();
                true
            }
            None => false,
        }
    }

    pub fn end(&self) -> Option<End> {
        if self.board.moves().is_empty() {
            return Some(if self.board.is_check() { End::Mate } else { End::Stalemate });
        }
        let sum = self.board.sum();
        match () {
            _ if !self.board.is_enough() => Some(End::NotEnough),
            _ if self.board.quiet >= 100 => Some(End::FiftyMoves),
            _ if self.before.iter().filter(|board| board.sum() == sum).count() >= 2 => Some(End::Repetition),
            _ => None,
        }
    }

    /// The last moves the way they are written: `Nf3`, `exd5`, `O-O`, `Qh5#`.
    pub fn written(&self, last: usize) -> Vec<String> {
        let from = self.played.len().saturating_sub(last);
        (from..self.played.len()).map(|i| write(&self.before[i], self.played[i])).collect()
    }

    /// What was taken from each side: from white, from black.
    pub fn taken(&self) -> [Vec<i8>; 2] {
        let start = Board::default();
        [1, -1].map(|side| {
            let count = |board: &Board, kind: i8| board.cells.iter().filter(|cell| **cell == kind * side).count();
            let grown = self.played.iter().zip(&self.before).filter(|(step, board)| step.becomes != 0 && board.side() == side).count();
            [QUEEN, ROOK, BISHOP, KNIGHT, PAWN]
                .into_iter()
                .flat_map(|kind| {
                    let had = count(&start, kind) - if kind == PAWN { grown } else { 0 };
                    std::iter::repeat_n(kind, had.saturating_sub(count(&self.board, kind)))
                })
                .collect()
        })
    }
}

fn write(board: &Board, step: Move) -> String {
    let kind = board.cells[step.from as usize].abs();
    let next = board.after(step);
    let end = match (next.is_check(), next.moves().is_empty()) {
        (true, true) => "#",
        (true, false) => "+",
        _ => "",
    };
    if kind == KING && step.from.abs_diff(step.to) == 2 {
        return format!("{}{end}", if step.to > step.from { "O-O" } else { "O-O-O" });
    }
    let letter = |kind: i8| ["", "", "N", "B", "R", "Q", "K"][kind as usize];
    let takes = board.cells[step.to as usize] != 0 || (kind == PAWN && board.jumped == Some(step.to));
    let from = name(step.from);
    let mut own = String::new();
    if kind == PAWN && takes {
        own.push_str(&from[..1]);
    } else if kind != PAWN {
        // Two of the same kind could go there.
        let others: Vec<u8> = board
            .moves()
            .into_iter()
            .filter(|other| other.to == step.to && other.from != step.from && board.cells[other.from as usize].abs() == kind)
            .map(|other| other.from)
            .collect();
        if !others.is_empty() {
            let same_file = others.iter().any(|other| other % 8 == step.from % 8);
            let same_row = others.iter().any(|other| other / 8 == step.from / 8);
            own.push_str(match (same_file, same_row) {
                (false, _) => &from[..1],
                (true, false) => &from[1..],
                _ => &from,
            });
        }
    }
    let becomes = if step.becomes != 0 { format!("={}", letter(step.becomes)) } else { String::new() };
    format!("{}{own}{}{}{becomes}{end}", letter(kind), if takes { "x" } else { "" }, name(step.to))
}

#[derive(Clone, Copy, Default)]
struct Known {
    sum: u64,
    step: Move,
    worth: i32,
    depth: i8,
    /// 1 is exact, 2 at least, 3 at most.
    kind: u8,
}

struct Thinker {
    until: Instant,
    stop: Arc<AtomicBool>,
    count: u64,
    is_out: bool,
    table: Vec<Known>,
    /// Quiet moves that were good at this depth.
    good: [[Move; 2]; 64],
    /// The positions on the way here, for repetitions.
    path: Vec<u64>,
}

impl Thinker {
    fn is_over(&mut self) -> bool {
        self.count += 1;
        if self.count.is_multiple_of(1024) && (Instant::now() >= self.until || self.stop.load(Ordering::Relaxed)) {
            self.is_out = true;
        }
        self.is_out
    }

    fn sort(&self, board: &Board, steps: &mut [Move], first: Move, deep: usize) {
        steps.sort_by_cached_key(|step| {
            let taken = board.cells[step.to as usize].unsigned_abs() as usize;
            let own = board.cells[step.from as usize].unsigned_abs() as usize;
            -match () {
                _ if *step == first => 1_000_000,
                _ if taken > 0 || step.becomes != 0 => 100_000 + WORTH[taken] * 10 - WORTH[own] / 10 + WORTH[step.becomes as usize],
                _ if self.good[deep.min(63)].contains(step) => 50_000,
                _ => 0,
            }
        });
    }

    /// Only takes, until it is quiet. Otherwise it would stop in the middle of an exchange.
    fn calm(&mut self, board: &Board, mut low: i32, high: i32, deep: usize) -> i32 {
        if self.is_over() {
            return 0;
        }
        let now = board.worth();
        if now >= high || deep > 40 {
            return now;
        }
        low = low.max(now);
        let mut steps = board.ideas(true);
        self.sort(board, &mut steps, Move::default(), 63);
        for step in steps {
            // Not even with a present would this be worth it.
            if now + WORTH[board.cells[step.to as usize].unsigned_abs() as usize] + 200 + WORTH[step.becomes as usize] < low {
                continue;
            }
            let next = board.after(step);
            if !board.is_legal(&next) {
                continue;
            }
            let worth = -self.calm(&next, -high, -low, deep + 1);
            if self.is_out {
                return 0;
            }
            if worth >= high {
                return worth;
            }
            low = low.max(worth);
        }
        low
    }

    fn search(&mut self, board: &Board, mut low: i32, high: i32, depth: i32, deep: usize) -> i32 {
        if self.is_over() {
            return 0;
        }
        let sum = board.sum();
        if deep > 0 && (board.quiet >= 100 || self.path.contains(&sum) || !board.is_enough()) {
            return 0;
        }
        let is_check = board.is_check();
        let depth = depth + i32::from(is_check);
        if depth <= 0 || deep >= 60 {
            return self.calm(board, low, high, deep);
        }
        let known = self.table[sum as usize % TABLE];
        let first = if known.sum == sum { known.step } else { Move::default() };
        if known.sum == sum && known.depth as i32 >= depth && deep > 0 {
            match known.kind {
                1 => return known.worth,
                2 if known.worth >= high => return known.worth,
                3 if known.worth <= low => return known.worth,
                _ => {}
            }
        }
        // If even doing nothing is good enough, a move is too. With few pieces left that is not true: sometimes every move hurts.
        let pieces = board.cells.iter().filter(|cell| (KNIGHT..KING).contains(&(**cell * board.side()))).count();
        if deep > 0 && depth >= 3 && !is_check && pieces > 1 && board.worth() >= high {
            let pass = Board { is_white: !board.is_white, jumped: None, ..board.clone() };
            let worth = -self.search(&pass, -high, -high + 1, depth - 3, deep + 1);
            if self.is_out {
                return 0;
            }
            if worth >= high && worth < MATE - 100 {
                return worth;
            }
        }
        let mut steps = board.ideas(false);
        self.sort(board, &mut steps, first, deep);
        self.path.push(sum);
        let (mut best, mut best_step, start, mut count) = (-MATE * 2, Move::default(), low, 0);
        for step in steps {
            let next = board.after(step);
            if !board.is_legal(&next) {
                continue;
            }
            count += 1;
            let is_quiet = board.cells[step.to as usize] == 0 && step.becomes == 0;
            // The first one is looked at closely, late quiet ones only briefly unless they surprise.
            let less = i32::from(count > 4 && depth >= 3 && is_quiet && !is_check);
            let mut worth = if count == 1 { -self.search(&next, -high, -low, depth - 1, deep + 1) } else { -self.search(&next, -low - 1, -low, depth - 1 - less, deep + 1) };
            if count > 1 && worth > low && (worth < high || less > 0) && !self.is_out {
                worth = -self.search(&next, -high, -low, depth - 1, deep + 1);
            }
            if self.is_out {
                self.path.pop();
                return 0;
            }
            if worth > best {
                (best, best_step) = (worth, step);
            }
            low = low.max(worth);
            if low >= high {
                if is_quiet && self.good[deep.min(63)][0] != step {
                    self.good[deep.min(63)] = [step, self.good[deep.min(63)][0]];
                }
                break;
            }
        }
        self.path.pop();
        if count == 0 {
            return if is_check { deep as i32 - MATE } else { 0 };
        }
        let kind = if best >= high {
            2
        } else if best > start {
            1
        } else {
            3
        };
        self.table[sum as usize % TABLE] = Known { sum, step: best_step, worth: best, depth: depth as i8, kind };
        best
    }
}

/// How well it plays: the time it takes, how deep it looks and how careless it is.
pub const LEVELS: [(u64, i32, i32); 5] = [(60, 1, 160), (120, 2, 70), (250, 4, 20), (500, 64, 0), (1500, 64, 0)];

/// The best move it finds for this level. `luck` makes the easy ones play differently every time.
pub fn think(game: &Game, level: usize, stop: Arc<AtomicBool>, luck: u64) -> Option<Move> {
    let (ms, deepest, careless) = LEVELS[level.min(LEVELS.len() - 1)];
    let board = &game.board;
    let steps = board.moves();
    if steps.len() < 2 {
        return steps.first().copied();
    }
    let path: Vec<u64> = game.before.iter().map(Board::sum).collect();
    let mut thinker =
        Thinker { until: Instant::now() + Duration::from_millis(ms), stop, count: 0, is_out: false, table: vec![Known::default(); TABLE], good: [[Move::default(); 2]; 64], path };
    let mut dice = luck | 1;
    let mut roll = |most: i32| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        if most == 0 { 0 } else { (dice % most as u64) as i32 }
    };
    if careless > 0 {
        // It looks at every move for itself and is wrong by a little.
        let mut rated: Vec<(i32, Move)> = Vec::new();
        for step in steps {
            let worth = -thinker.search(&board.after(step), -MATE * 2, MATE * 2, deepest - 1, 1);
            if !thinker.is_out {
                rated.push((worth + roll(careless), step));
            }
        }
        return rated.into_iter().max_by_key(|(worth, _)| *worth).map(|(_, step)| step).or_else(|| board.moves().first().copied());
    }
    let mut best = steps[0];
    for depth in 1..=deepest {
        thinker.search(board, -MATE * 2, MATE * 2, depth, 0);
        if thinker.is_out {
            break;
        }
        let known = thinker.table[board.sum() as usize % TABLE];
        if known.sum == board.sum() && steps.contains(&known.step) {
            best = known.step;
        }
        if known.worth.abs() > MATE - 100 {
            break;
        }
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A position as chess players write it.
    fn board(text: &str) -> Board {
        let mut parts = text.split(' ');
        let mut cells = [0; 64];
        let mut at = 0;
        for ch in parts.next().unwrap().chars() {
            match ch {
                '/' => {}
                '1'..='8' => at += ch as usize - '0' as usize,
                ch => {
                    let kind = "pnbrqk".find(ch.to_ascii_lowercase()).unwrap() as i8 + 1;
                    cells[at] = if ch.is_ascii_uppercase() { kind } else { -kind };
                    at += 1;
                }
            }
        }
        let is_white = parts.next() == Some("w");
        let castles = parts.next().unwrap();
        let jumped = parts.next().filter(|name| *name != "-").map(square);
        Board { cells, is_white, castles: ['K', 'Q', 'k', 'q'].map(|ch| castles.contains(ch)), jumped, quiet: 0 }
    }

    fn square(name: &str) -> u8 {
        let bytes = name.as_bytes();
        bytes[0] - b'a' + (b'8' - bytes[1]) * 8
    }

    fn count(board: &Board, depth: u32) -> u64 {
        if depth == 0 { 1 } else { board.moves().into_iter().map(|step| count(&board.after(step), depth - 1)).sum() }
    }

    /// How many ways a game can go on is known for these positions. They have every special rule in them.
    #[test]
    fn knows_the_rules() {
        assert_eq!([1, 2, 3, 4].map(|depth| count(&Board::default(), depth)), [20, 400, 8902, 197_281]);
        for (text, wanted) in [
            ("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq -", [48, 2039, 97_862]),
            ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - -", [14, 191, 2812]),
            ("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq -", [6, 264, 9467]),
            ("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ -", [44, 1486, 62_379]),
        ] {
            assert_eq!([1, 2, 3].map(|depth| count(&board(text), depth)), wanted, "{text}");
        }
    }

    fn play(game: &mut Game, steps: &str) {
        for text in steps.split_whitespace() {
            let step = Move { from: square(&text[..2]), to: square(&text[2..4]), becomes: if text.len() > 4 { QUEEN } else { 0 } };
            assert!(game.play(step), "{text}");
        }
    }

    #[test]
    fn writes_and_ends_games() {
        let mut game = Game::default();
        play(&mut game, "e2e4 e7e5 d1h5 b8c6 f1c4 g8f6 h5f7");
        assert_eq!(game.written(9), ["e4", "e5", "Qh5", "Nc6", "Bc4", "Nf6", "Qxf7#"]);
        assert_eq!((game.end(), game.taken()), (Some(End::Mate), [vec![], vec![PAWN]]));
        assert!(!game.play(Move { from: 4, to: 5, becomes: 0 }) && game.take_back() && game.end().is_none());
        let mut game = Game::default();
        play(&mut game, "g1f3 g8f6 f3g1 f6g8 g1f3 g8f6 f3g1 f6g8");
        assert_eq!(game.end(), Some(End::Repetition));
        let mut game = Game { board: board("7k/5Q2/8/8/8/8/8/K7 b - -"), ..Game::default() };
        assert_eq!(game.end(), Some(End::Stalemate));
        game.board = board("7k/8/8/8/8/8/8/KN6 w - -");
        assert_eq!(game.end(), Some(End::NotEnough));
        let mut game = Game { board: board("r3k2r/8/8/8/8/8/1P6/R3K2R w KQkq -"), ..Game::default() };
        play(&mut game, "e1g1 e8c8");
        assert_eq!(game.written(2), ["O-O", "O-O-O"]);
    }

    fn best(text: &str, level: usize) -> String {
        let game = Game { board: board(text), ..Game::default() };
        let step = think(&game, level, Arc::default(), 7).unwrap();
        write(&game.board, step)
    }

    #[test]
    fn finds_what_a_player_would_find() {
        // A mate in one, a mate in two, a fork and a queen that hangs.
        assert_eq!(best("6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - -", 2), "Rd8#");
        assert_eq!(best("kbK5/pp6/1P6/8/8/8/8/R7 w - -", 3), "Ra6");
        assert_eq!(best("q3k3/8/8/3N4/8/8/8/4K3 w - -", 3), "Nc7+");
        assert_eq!(best("rnb1kbnr/pppp1ppp/8/4p1q1/3PP3/8/PPP2PPP/RNBQKBNR w KQkq -", 2), "Bxg5");
    }

    #[test]
    fn every_level_ends_its_game_by_the_rules() {
        for level in 0..3 {
            let mut game = Game::default();
            for i in 0..60 {
                let Some(step) = think(&game, level, Arc::default(), 99 + i) else { break };
                if game.end().is_some() {
                    break;
                }
                assert!(game.play(step), "level {level}: {step:?}");
            }
        }
        // Told to stop, it stops.
        let stop = Arc::new(AtomicBool::new(true));
        let start = Instant::now();
        assert!(think(&Game::default(), 4, stop, 1).is_some() && start.elapsed() < Duration::from_millis(400));
    }
}
