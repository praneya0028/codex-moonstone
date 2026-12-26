//! How wide the two sides are. You drag their edges with the mouse, and Codex always keeps enough columns.

use std::ops::Range;

use crate::color::Theme;
use crate::grid::*;
use crate::{board, chats, sidebar};

/// Codex keeps at least so many columns, however far you drag.
const KEEPS: usize = 78;
/// Columns of an edge that you can take hold of. All of them belong to the side, none to Codex.
const EDGE: usize = 2;
const GRIP: usize = 3;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side {
    Chats,
    Panel,
    Board,
}

/// The name of each side in the settings, and its least columns.
pub const SIDES: [(&str, usize); 3] = [("chats_width", 28), ("panel_width", 32), ("chess_width", 40)];

/// How wide you have made them, in that order. Zero is the normal width.
pub type Widths = [usize; 3];

/// Columns on the left and on the right of Codex. `right` is what stands there. Whether a side has room depends on the window alone.
pub fn share((cols, rows): (usize, usize), has_chats: bool, right: Option<Side>, widths: &Widths) -> (usize, usize) {
    let panel = match right {
        Some(Side::Board) => board::width(cols, rows),
        Some(_) => sidebar::width(cols, rows),
        None => 0,
    };
    let left = if has_chats { chats::width(cols, rows, panel) } else { 0 };
    // How wide a side would like to be when so many other columns are taken.
    let fit = |side: Side, normal: usize, other: usize| {
        let (own, least) = (widths[side as usize], SIDES[side as usize].1);
        if normal == 0 { 0 } else { if own == 0 { normal } else { own }.clamp(least, cols.saturating_sub(KEEPS + other).max(least)) }
    };
    let panel = right.map_or(0, |side| fit(side, panel, fit(Side::Chats, left, SIDES[side as usize].1)));
    (fit(Side::Chats, left, panel), panel)
}

/// The columns where a side can be taken: the last ones of the left side, the first ones of the right side.
pub fn edge(cols: usize, left: usize, panel: usize, side: Side) -> Range<usize> {
    match side {
        Side::Chats => left.saturating_sub(EDGE)..left,
        _ => cols - panel..(cols - panel + EDGE).min(cols),
    }
}

/// The width of a side whose edge is dragged to this column. It stops where Codex or the other side would get too narrow.
pub fn width_at(cols: usize, side: Side, x: usize, other: usize) -> usize {
    let wanted = if side == Side::Chats { x + 1 } else { cols.saturating_sub(x) };
    wanted.min(cols.saturating_sub(KEEPS + other)).max(SIDES[side as usize].1)
}

/// Shows where an edge can be taken, and lights all of it up under the mouse.
pub fn grip(canvas: &mut Grid, theme: &Theme, x: usize, is_lit: bool) {
    let Grid { cols, rows, .. } = *canvas;
    let middle = (rows / 2).saturating_sub(GRIP / 2);
    for y in if is_lit { 0..rows } else { middle..(middle + GRIP).min(rows) } {
        let color = if is_lit { theme.glow(y as f64 / rows as f64) } else { theme.palette.soft };
        canvas.cells[y * cols + x] = Cell::of('┃').fg(color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_always_keeps_its_columns() {
        for cols in 1..320 {
            for rows in [10, 16, 25, 28, 33, 63] {
                for (has_chats, right) in
                    [(false, None), (true, None), (false, Some(Side::Panel)), (true, Some(Side::Panel)), (false, Some(Side::Board)), (true, Some(Side::Board))]
                {
                    let normal = share((cols, rows), has_chats, right, &[0; 3]);
                    for widths in [[1, 1, 1], [500, 0, 0], [0, 500, 500], [500, 500, 500], [30, 60, 90]] {
                        let (left, panel) = share((cols, rows), has_chats, right, &widths);
                        assert_eq!((left > 0, panel > 0), (normal.0 > 0, normal.1 > 0), "{cols}x{rows}");
                        assert!(left + panel == 0 || cols - left - panel >= KEEPS, "{cols}x{rows} {widths:?}: {left} {panel}");
                        assert!((left == 0 || left >= 28) && (panel == 0 || panel >= 32));
                    }
                }
            }
        }
        // Without a wish of yours everything is as it was.
        assert_eq!(share((211, 63), true, Some(Side::Panel), &[0; 3]), (36, 40));
        assert_eq!((share((211, 63), true, Some(Side::Board), &[0; 3]), share((118, 25), false, Some(Side::Board), &[0; 3])), ((36, 56), (0, 40)));
        assert_eq!(share((211, 63), true, Some(Side::Panel), &[50, 70, 0]), (50, 70));
        // In a smaller window the right side gives way first.
        assert_eq!((share((190, 63), true, Some(Side::Panel), &[50, 70, 0]), share((176, 63), true, Some(Side::Panel), &[90, 70, 0])), ((50, 62), (66, 32)));
    }

    #[test]
    fn an_edge_follows_the_mouse() {
        assert_eq!((edge(200, 36, 40, Side::Chats), edge(200, 36, 40, Side::Panel)), (34..36, 160..162));
        assert_eq!((width_at(200, Side::Chats, 49, 40), width_at(200, Side::Board, 140, 36), width_at(200, Side::Panel, 200, 0)), (50, 60, 32));
        assert_eq!((width_at(200, Side::Chats, 190, 40), width_at(200, Side::Board, 3, 36)), (82, 86));
    }
}
