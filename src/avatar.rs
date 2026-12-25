//! The little companion at the top. It is drawn in square pixels, two in every cell. It wakes up with you, breathes and looks around
//! while Codex works, follows your typing with its eyes and jumps when the work is done.

use crate::color::{Color, Theme};
use crate::grid::Cell;
use crate::motion::Motion;

pub const COLUMNS: usize = 12;
pub const ROWS: usize = 4;

type Art = [&'static [u8; COLUMNS]; ROWS * 2];

/// b is the body, l its lit side, d its shaded side, w white, p pink, y yellow and n dark. The suit has R red, D dark red, G gold and
/// C light.
pub struct Avatar {
    pub name: &'static str,
    art: Art,
    /// Other shapes of the last two rows, for legs that move.
    steps: &'static [[&'static [u8; COLUMNS]; 2]],
    /// The top left pixel of each eye.
    eyes: [(usize, usize); 2],
    /// Big eyes are two pixels wide and have a glint.
    big: bool,
}

pub const AVATARS: [Avatar; 6] = [
    Avatar {
        name: "armor",
        art: [b"....RRRR....", b"..RRRCCRRR..", b".RRGGRRGGRR.", b"RRGGGGGGGGRD", b"RRGGGGGGGGRD", b".RGGGGGGGGD.", b"..DRGGGGRD..", b"..C.C..C.C.."],
        steps: &[[b"..DRGGGGRD..", b"..C.C..C.C.."], [b"..DRGGGGRD..", b"..C..CC..C.."]],
        eyes: [(3, 3), (7, 3)],
        big: true,
    },
    Avatar {
        name: "jelly",
        art: [b"............", b"...lllbbb...", b".lllbbbbbbb.", b"llbbbbbbbbbb", b"lbbbbbbbbbbd", b"bbpbbbbbbpbd", b".b.bb..bb.d.", b".b..b..b..d."],
        steps: &[[b".b.bb..bb.d.", b".b..b..b..d."], [b".b.bb..bb.d.", b"..b..b..b..d"], [b".b.bb..bb.d.", b".b..b..b..d."], [b".b.bb..bb.d.", b"b..b..b..d.."]],
        eyes: [(3, 3), (7, 3)],
        big: true,
    },
    Avatar {
        name: "cat",
        art: [b"............", b".b........b.", b".bbb....bbb.", b".llbbbbbbbb.", b".lbbbbbbbbd.", b".bbbbbbbbbd.", b".bbbbppbbbd.", b"..bbbbbbbd.."],
        steps: &[],
        eyes: [(3, 4), (7, 4)],
        big: true,
    },
    Avatar {
        name: "owl",
        art: [b"............", b".l........b.", b".lbbbbbbbbb.", b".bwwwbbwwwb.", b".bwwwbbwwwd.", b".bwwwyywwwd.", b".bblbbbblbd.", b"..bbbbbbbd.."],
        steps: &[],
        eyes: [(3, 4), (8, 4)],
        big: false,
    },
    Avatar {
        name: "fox",
        art: [b"............", b".b........b.", b".bbb....bbb.", b".llbbbbbbbb.", b".lbbbbbbbbd.", b".wwbbbbbbww.", b"..wwwnnwww..", b"....wwww...."],
        steps: &[],
        eyes: [(3, 4), (8, 4)],
        big: false,
    },
    Avatar {
        name: "bunny",
        art: [b"...lb..lb...", b"...bp..pb...", b"...bb..bb...", b"..lbbbbbbb..", b".lbbbbbbbbd.", b".bbbbppbbbd.", b".bbbbbbbbbd.", b"..bbbbbbbd.."],
        steps: &[],
        eyes: [(3, 4), (8, 4)],
        big: false,
    },
];

const WHITE: Color = Color::rgb(0xffffff);
const PINK: Color = Color::rgb(0xff9ec4);
const YELLOW: Color = Color::rgb(0xffc857);
const RED: Color = Color::rgb(0xd0202f);
const DARK_RED: Color = Color::rgb(0x7d0f1c);
const GOLD: Color = Color::rgb(0xf7bd55);
const LIGHT: Color = Color::rgb(0x8fdcff);
/// Where the pixels come from when it appears: any order that looks random.
const SCATTER: [usize; 8] = [5, 2, 7, 0, 6, 3, 1, 4];

impl Avatar {
    pub fn named(name: &str) -> &'static Avatar {
        AVATARS.iter().find(|avatar| avatar.name == name).unwrap_or(&AVATARS[0])
    }

    pub fn draw(&self, theme: &Theme, motion: &Motion, wake: f64) -> [[Cell; COLUMNS]; ROWS] {
        let palette = &theme.palette;
        let busy = motion.is_going() && !motion.still;
        let lift = motion.lift();
        let look = motion.look();
        let closed = wake < 0.7 || motion.blink();
        let step = busy.then(|| self.steps.get(motion.step() % self.steps.len().max(1))).flatten();
        let shade = palette.body.mix(Color::rgb(0x101828), 0.28);
        let eye = |x: usize, y: usize| {
            let size = 1 + usize::from(self.big);
            self.eyes.iter().find_map(|&(left, top)| {
                let left = left.saturating_add_signed(look);
                let (dx, dy) = (x.checked_sub(left)?, y.checked_sub(top)?);
                (dx < size && dy < size).then_some((dx, dy))
            })
        };
        let pixel = |x: usize, y: usize| -> Color {
            let y = y + lift;
            if y >= ROWS * 2 || (wake < 0.55 && (SCATTER[(x * 3 + y * 5) % 8] + 1) as f64 > wake / 0.55 * 8.0) {
                return Color::NONE;
            }
            let row = step.filter(|_| y >= 6).map_or(self.art[y], |step| step[y - 6]);
            let color = match row[x] {
                b'b' => palette.body,
                b'l' => palette.lit,
                b'd' => shade,
                b'w' => WHITE,
                b'p' => PINK,
                b'y' => YELLOW,
                b'n' => palette.eyes,
                b'R' => RED,
                b'D' => DARK_RED,
                b'G' => GOLD,
                b'C' => LIGHT,
                _ => return Color::NONE,
            };
            match eye(x, y) {
                // Closed eyes are a line at the bottom of the open ones.
                Some((_, dy)) if closed && self.big && dy == 0 => color,
                Some((0, 0)) if self.big && !closed => WHITE,
                Some(_) if self.name == "armor" && !closed => LIGHT,
                Some(_) => palette.eyes,
                // While Codex works, light glides over it.
                None if busy && matches!(row[x], b'b' | b'l' | b'd') => color.mix(WHITE, motion.gleam(x + y) * 0.6),
                None => color,
            }
        };
        std::array::from_fn(|row| {
            std::array::from_fn(|x| match (pixel(x, row * 2), pixel(x, row * 2 + 1)) {
                (top, bottom) if top.is_none() && bottom.is_none() => Cell::default(),
                (top, bottom) if top == bottom => Cell::default().bg(top),
                (top, bottom) if bottom.is_none() => Cell::of('▀').fg(top),
                (top, bottom) if top.is_none() => Cell::of('▄').fg(bottom),
                (top, bottom) => Cell::of('▀').fg(top).bg(bottom),
            })
        })
    }
}
