//! The chess pieces and the board as a picture. Every piece is a few curves of our own, so it is sharp at any size.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};

use crate::chess::{BISHOP, KING, KNIGHT, PAWN, QUEEN, ROOK};
use crate::sprite::file;

/// Light and dark squares, and what lies on the squares of the last move, of a check and of the piece you hold.
pub const LIGHT: u32 = 0xe9eacf;
pub const DARK: u32 = 0x6d9150;
pub const MOVED: u32 = 0xf3ee62;
pub const DANGER: u32 = 0xe8452f;
/// Samples of a pixel in each direction.
const FINE: usize = 4;
const LINE: f32 = 4.2;

struct Art {
    /// Closed shapes, in a square of 100.
    shapes: &'static [&'static str],
    lines: &'static [&'static str],
    dots: &'static [(f32, f32, f32)],
}

const FOOT: &str = "M21 89 Q20 79 30 77 L70 77 Q80 79 79 89 Z";

fn art(kind: i8) -> Art {
    match kind {
        PAWN => Art {
            shapes: &["M25 89 Q24 79 33 76 Q45 67 44 53 L38 53 Q35 49 39 46 Q31 41 31 32 Q31 15 50 15 Q69 15 69 32 Q69 41 61 46 Q65 49 62 53 L56 53 Q55 67 67 76 Q76 79 75 89 Z"],
            lines: &[],
            dots: &[],
        },
        ROOK => Art {
            shapes: &["M33 78 L36 43 L64 43 L67 78 Z", "M27 43 L26 18 L38 18 L38 26 L45 26 L45 18 L55 18 L55 26 L62 26 L62 18 L74 18 L73 43 Z", FOOT],
            lines: &["M29 36 L71 36"],
            dots: &[],
        },
        KNIGHT => Art {
            shapes: &[
                "M27 89 Q26 80 34 77 Q33 63 46 52 Q51 47 50 41 Q42 49 33 50 Q29 58 22 56 Q13 54 14 46 Q15 40 21 34 Q25 22 35 18 L34 7 Q42 9 46 15 Q67 15 76 36 Q84 55 79 77 Q86 80 85 89 Z",
            ],
            lines: &["M55 23 Q71 35 69 66"],
            dots: &[(36.0, 30.0, 3.1), (20.5, 47.5, 1.9)],
        },
        BISHOP => Art {
            shapes: &[
                "M50 6 Q56 6 56 12 Q56 16 53 18 Q70 27 70 41 Q70 51 61 57 L39 57 Q30 51 30 41 Q30 27 47 18 Q44 16 44 12 Q44 6 50 6 Z",
                "M36 57 L64 57 Q67 62 63 66 L37 66 Q33 62 36 57 Z",
                "M41 66 L59 66 Q59 75 68 79 L32 79 Q41 75 41 66 Z",
                FOOT,
            ],
            lines: &["M58 27 L50 41"],
            dots: &[],
        },
        QUEEN => Art {
            shapes: &[
                "M31 78 Q33 68 29 60 L16 31 L34 47 L37 20 L50 43 L63 20 L66 47 L84 31 L71 60 Q67 68 69 78 Z",
                "M16 21 Q22 21 22 27 Q22 33 16 33 Q10 33 10 27 Q10 21 16 21 Z",
                "M37 9 Q43 9 43 15 Q43 21 37 21 Q31 21 31 15 Q31 9 37 9 Z",
                "M63 9 Q69 9 69 15 Q69 21 63 21 Q57 21 57 15 Q57 9 63 9 Z",
                "M84 21 Q90 21 90 27 Q90 33 84 33 Q78 33 78 27 Q78 21 84 21 Z",
                FOOT,
            ],
            lines: &["M31 64 Q50 58 69 64"],
            dots: &[],
        },
        KING => Art {
            shapes: &[
                "M45 4 L55 4 L55 11 L62 11 L62 20 L55 20 L55 30 L45 30 L45 20 L38 20 L38 11 L45 11 Z",
                "M50 27 Q60 35 50 52 Q40 35 50 27 Z",
                "M31 78 Q33 70 29 64 Q12 54 15 42 Q19 29 34 31 Q46 33 50 48 Q54 33 66 31 Q81 29 85 42 Q88 54 71 64 Q67 70 69 78 Z",
                FOOT,
            ],
            lines: &["M30 65 Q50 58 70 65"],
            dots: &[],
        },
        _ => Art { shapes: &[], lines: &[], dots: &[] },
    }
}

type Point = (f32, f32);

/// `M x y L x y Q x y x y Z` as points.
fn points(path: &str) -> Vec<Point> {
    let mut words = path.split(' ').peekable();
    let mut points: Vec<Point> = Vec::new();
    let mut kind = 'L';
    while let Some(word) = words.peek() {
        if let Some(letter) = word.chars().next().filter(|ch| ch.is_ascii_uppercase()) {
            kind = letter;
            let rest = &words.next().unwrap()[1..];
            if letter == 'Z' {
                points.push(points[0]);
                continue;
            }
            let mut next = |first: Option<&str>| first.map_or_else(|| words.next().unwrap_or("0"), |word| word).parse::<f32>().unwrap_or(0.0);
            let (x, y) = (next(Some(rest)), next(None));
            if kind == 'Q' {
                let (from, end) = (*points.last().unwrap_or(&(x, y)), (next(None), next(None)));
                for i in 1..=12 {
                    let t = i as f32 / 12.0;
                    let at = |a: f32, b: f32, c: f32| (1.0 - t) * (1.0 - t) * a + 2.0 * t * (1.0 - t) * b + t * t * c;
                    points.push((at(from.0, x, end.0), at(from.1, y, end.1)));
                }
            } else {
                points.push((x, y));
            }
        } else {
            words.next();
        }
    }
    let _ = kind;
    points
}

fn is_inside(points: &[Point], (x, y): Point) -> bool {
    points.windows(2).filter(|pair| (pair[0].1 > y) != (pair[1].1 > y) && x < (pair[1].0 - pair[0].0) * (y - pair[0].1) / (pair[1].1 - pair[0].1) + pair[0].0).count() % 2 == 1
}

fn is_near(points: &[Point], (x, y): Point, far: f32) -> bool {
    points.windows(2).any(|pair| {
        let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
        let (dx, dy) = (bx - ax, by - ay);
        let t = if dx == 0.0 && dy == 0.0 { 0.0 } else { (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0) };
        let (px, py) = (ax + dx * t - x, ay + dy * t - y);
        px * px + py * py < far * far
    })
}

fn rgb(color: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| (color >> shift & 255) as f32)
}

/// A piece of so many pixels: red, green, blue and how solid, for every pixel.
fn piece(piece: i8, size: usize) -> Vec<[f32; 4]> {
    let art = art(piece.abs());
    let (fill, shade, edge) = if piece > 0 { (0xfafafa, 0xd3d3d0, 0x34322f) } else { (0x5b5856, 0x474442, 0x1c1a19) };
    // On a dark piece the inner lines are lighter than it is.
    let inner = rgb(if piece > 0 { edge } else { 0x8a8683 });
    let [fill, shade, edge] = [fill, shade, edge].map(rgb);
    let shapes: Vec<Vec<Point>> = art.shapes.iter().map(|path| points(path)).collect();
    let lines: Vec<Vec<Point>> = art.lines.iter().map(|path| points(path)).collect();
    let mut pixels = vec![[0.0; 4]; size * size];
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let mut sum = [0.0f32; 4];
        for k in 0..FINE * FINE {
            let at = |pixel: usize, k: usize| (pixel as f32 + (k as f32 + 0.5) / FINE as f32) * 100.0 / size as f32;
            let place = (at(i % size, k % FINE), at(i / size, k / FINE));
            let mut color = None;
            for shape in &shapes {
                if is_near(shape, place, LINE / 2.0) {
                    color = Some(edge);
                } else if is_inside(shape, place) {
                    // The light comes from the left.
                    color = Some(if is_inside(shape, (place.0 + 9.0, place.1 + 1.0)) { fill } else { shade });
                }
            }
            if lines.iter().any(|line| is_near(line, place, LINE * 0.42)) || art.dots.iter().any(|(x, y, r)| (place.0 - x).powi(2) + (place.1 - y).powi(2) < r * r) {
                color = Some(inner);
            }
            if let Some(color) = color {
                (0..3).for_each(|k| sum[k] += color[k]);
                sum[3] += 1.0;
            }
        }
        if sum[3] > 0.0 {
            *pixel = [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], sum[3] / (FINE * FINE) as f32];
        }
    }
    pixels
}

/// What a square shows besides its piece.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Mark {
    pub is_moved: bool,
    pub is_danger: bool,
    /// The piece you hold can go here.
    pub is_goal: bool,
}

/// Everything on the board, as you look at it: rows from top to bottom.
pub struct Scene {
    pub cells: [i8; 64],
    pub marks: [Mark; 64],
    /// A piece on its way, with its column and row on the board.
    pub flying: Option<(i8, f32, f32)>,
}

type Pixels = Vec<[f32; 4]>;

#[derive(Default)]
pub struct Set {
    size: usize,
    pieces: HashMap<i8, Pixels>,
    /// They are drawn once for every size, by a thread of its own.
    coming: Option<Receiver<HashMap<i8, Pixels>>>,
}

impl Set {
    /// Whether the pieces for a board of this size are ready. The first call starts to draw them.
    pub fn is_ready(&mut self, (wide, tall): (usize, usize)) -> bool {
        let size = (wide.min(tall) / 8).max(4);
        if self.size != size {
            let (send, coming) = channel();
            (self.size, self.coming) = (size, Some(coming));
            std::thread::spawn(move || send.send((-KING..=KING).filter(|kind| *kind != 0).map(|kind| (kind, piece(kind, size))).collect()));
        }
        if let Some(pieces) = self.coming.as_ref().and_then(|coming| coming.try_recv().ok()) {
            (self.pieces, self.coming) = (pieces, None);
        }
        self.coming.is_none()
    }

    /// The board as a PNG of this size.
    pub fn draw(&self, scene: &Scene, (wide, tall): (usize, usize)) -> Vec<u8> {
        let size = self.size;
        let mut pixels = vec![0u8; (wide * 3 + 1) * tall];
        let (across, down) = (wide as f32 / 8.0, tall as f32 / 8.0);
        let mut put = |x: usize, y: usize, color: [f32; 3], much: f32| {
            if x < wide && y < tall {
                let at = y * (wide * 3 + 1) + 1 + x * 3;
                for k in 0..3 {
                    pixels[at + k] = (pixels[at + k] as f32 + (color[k] - pixels[at + k] as f32) * much).round() as u8;
                }
            }
        };
        for y in 0..tall {
            for x in 0..wide {
                let (column, row) = ((x as f32 / across) as usize, (y as f32 / down) as usize);
                let mark = scene.marks[row * 8 + column];
                put(x, y, rgb(if (column + row).is_multiple_of(2) { LIGHT } else { DARK }), 1.0);
                if mark.is_moved {
                    put(x, y, rgb(MOVED), 0.5);
                }
                // How far it is from the middle of the square, in squares.
                let (dx, dy) = ((x as f32 + 0.5) / across - column as f32 - 0.5, ((y as f32 + 0.5) / down) - row as f32 - 0.5);
                let far = (dx * dx + dy * dy).sqrt();
                if mark.is_danger {
                    put(x, y, rgb(DANGER), (1.0 - far / 0.66).clamp(0.0, 1.0) * 0.9);
                }
                if mark.is_goal {
                    let edge = 1.0 / across;
                    let is_taken = scene.cells[row * 8 + column] != 0;
                    let much = if is_taken { ((0.5 - far) / edge).clamp(0.0, 1.0) * ((far - 0.40) / edge).clamp(0.0, 1.0) } else { ((0.16 - far) / edge).clamp(0.0, 1.0) };
                    put(x, y, [0.0; 3], much * 0.2);
                }
            }
        }
        let standing = (0..64).filter(|i| scene.cells[*i] != 0).map(|i| (scene.cells[i], (i % 8) as f32, (i / 8) as f32));
        for (kind, column, row) in standing.chain(scene.flying) {
            let Some(art) = self.pieces.get(&kind) else { continue };
            let (left, top) = (((column + 0.5) * across - size as f32 / 2.0).round() as i32, ((row + 0.5) * down - size as f32 / 2.0).round() as i32);
            for (i, [r, g, b, much]) in art.iter().enumerate().filter(|(_, pixel)| pixel[3] > 0.0) {
                let (x, y) = (left + (i % size) as i32, top + (i / size) as i32);
                if x >= 0 && y >= 0 {
                    put(x as usize, y as usize, [*r, *g, *b], *much);
                }
            }
        }
        file((wide, tall), 2, &[], &pixels, 6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chess::Board;

    /// `BOARD_OUT=<folder> cargo test pieces` writes them down to look at.
    #[test]
    fn draws_the_board() {
        let mut marks = [Mark::default(); 64];
        (marks[52].is_moved, marks[36].is_moved, marks[4].is_danger, marks[12].is_goal, marks[28].is_goal) = (true, true, true, true, true);
        let scene = Scene { cells: Board::default().cells, marks, flying: Some((QUEEN, 3.4, 4.2)) };
        for size in [(808, 816), (404, 408), (268, 272), (9, 5), (1, 1)] {
            let mut set = Set::default();
            while !set.is_ready(size) {
                std::thread::yield_now();
            }
            let png = set.draw(&scene, size);
            assert!(png.starts_with(b"\x89PNG") && png.len() < 200_000, "{}", png.len());
            if let Ok(folder) = std::env::var("BOARD_OUT") {
                std::fs::write(format!("{folder}/board-{}.png", size.0), png).unwrap();
            }
        }
    }
}
