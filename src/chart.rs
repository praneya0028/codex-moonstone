//! Puts the areas of a project into rows of boxes and finds a way for the lines between them. Nothing here moves: the same project gives
//! the same picture every time.

use crate::areas::Area;

pub type Place = (usize, usize, usize, usize);
type Point = (usize, usize);

const LEAST: usize = 22;
const WIDEST: usize = 34;
const ACROSS: usize = 3;
/// Rows of a box: with one more there is room for a longer sentence. And rows between two of them for the lines.
const TALL: [usize; 2] = [6, 5];
const DOWN: usize = 3;
const MOST_COLUMNS: usize = 5;
/// Lines that every area shows by itself: to what it needs most.
const MAIN: usize = 2;

pub const UP: u8 = 1;
pub const BELOW: u8 = 2;
pub const LEFT: u8 = 4;
pub const RIGHT: u8 = 8;

pub struct Line {
    pub from: usize,
    pub to: usize,
    /// Corners on its way from one box down to the other.
    pub way: Vec<Point>,
    /// It is there all the time, and not only when you point at one of its ends.
    pub is_main: bool,
}

pub struct Chart {
    /// By area: column, row, columns and rows.
    pub boxes: Vec<Place>,
    pub lines: Vec<Line>,
    /// The row above the areas that stand next to the project.
    pub beside: Option<usize>,
    pub tall: usize,
}

/// The areas in lines of at most `most`, each next to those it has to do with.
fn arrange(areas: &[Area], most: usize) -> Vec<Vec<usize>> {
    let last = areas.iter().map(|area| area.row).max().unwrap_or(0);
    let mut rows: Vec<Vec<usize>> = (0..=last).map(|row| (0..areas.len()).filter(|&i| areas[i].row == row).collect()).collect();
    let mut at = vec![0.0f64; areas.len()];
    let set = |row: &[usize], at: &mut Vec<f64>| row.iter().enumerate().for_each(|(i, &area)| at[area] = (i as f64 + 0.5) / row.len() as f64);
    rows.iter().for_each(|row| set(row, &mut at));
    for _ in 0..4 {
        for row in &mut rows {
            let middle = |i: usize| {
                let links = || areas[i].uses.iter().chain(&areas[i].used_by).filter(|link| areas[link.0].row != areas[i].row);
                let all: f64 = links().map(|link| link.1 as f64).sum();
                if all == 0.0 { at[i] } else { links().map(|link| at[link.0] * link.1 as f64).sum::<f64>() / all }
            };
            let mut keys: Vec<(f64, usize)> = row.iter().map(|&i| (middle(i), i)).collect();
            keys.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            *row = keys.into_iter().map(|key| key.1).collect();
            set(row, &mut at);
        }
    }
    // A long row becomes two that are about as long.
    rows.into_iter().filter(|row| !row.is_empty()).flat_map(|row| row.chunks(row.len().div_ceil(row.len().div_ceil(most))).map(<[usize]>::to_vec).collect::<Vec<_>>()).collect()
}

impl Chart {
    pub fn new(areas: &[Area], cols: usize, room: usize) -> Chart {
        let most = ((cols + ACROSS) / (LEAST + ACROSS)).clamp(1, MOST_COLUMNS);
        let rows = arrange(areas, most);
        let longest = rows.iter().map(Vec::len).max().unwrap_or(1).max(2.min(most));
        let wide = ((cols + ACROSS) / longest).saturating_sub(ACROSS).clamp(LEAST.min(cols), WIDEST);
        let mut boxes = vec![(0, 0, 0, 0); areas.len()];
        let fits = |tall: &&usize| rows.len() * (**tall + DOWN) + 2 <= room + DOWN;
        let tall = *TALL.iter().find(fits).unwrap_or(&TALL[1]);
        let (mut y, mut beside) = (0, None);
        for row in &rows {
            if areas[row[0]].is_beside && beside.is_none() {
                beside = Some(y);
                y += 2;
            }
            let all = row.len() * (wide + ACROSS) - ACROSS;
            for (i, &area) in row.iter().enumerate() {
                boxes[area] = (cols.saturating_sub(all) / 2 + i * (wide + ACROSS), y, wide, tall);
            }
            y += tall + DOWN;
        }
        let mut chart = Chart { boxes, lines: Vec::new(), beside, tall: y.saturating_sub(DOWN) };
        chart.connect(areas, &rows);
        chart
    }

    fn connect(&mut self, areas: &[Area], rows: &[Vec<usize>]) {
        let row_of = |area: usize| rows.iter().position(|row| row.contains(&area)).unwrap_or(0);
        for (from, area) in areas.iter().enumerate().filter(|(_, area)| !area.is_beside) {
            let below = area.uses.iter().filter(|link| !areas[link.0].is_beside && row_of(link.0) > row_of(from));
            for (i, &(to, _)) in below.enumerate() {
                let way = self.way(from, to, &rows[row_of(from) + 1..row_of(to)]);
                self.lines.push(Line { from, to, way, is_main: i < MAIN });
            }
        }
        // Nobody stands there without a line, when there is one.
        for (to, area) in areas.iter().enumerate() {
            if !self.lines.iter().any(|line| line.to == to && line.is_main) {
                let strongest = area.used_by.iter().find_map(|link| self.lines.iter().position(|line| line.from == link.0 && line.to == to));
                if let Some(at) = strongest {
                    self.lines[at].is_main = true;
                }
            }
        }
    }

    fn way(&self, from: usize, to: usize, between: &[Vec<usize>]) -> Vec<Point> {
        let middle = |area: usize| self.boxes[area].0 + self.boxes[area].2 / 2;
        // Two lines out of neighbors run in different rows.
        let lane = from % 2;
        let mut x = middle(from);
        let mut way = vec![(x, self.boxes[from].1 + self.boxes[from].3)];
        let turn = |way: &mut Vec<Point>, x: &mut usize, next: usize, y: usize| {
            if *x != next {
                way.extend([(*x, y), (next, y)]);
                *x = next;
            }
        };
        for row in between {
            // Through the closest gap between the boxes of that row.
            let mut gaps: Vec<usize> = row.iter().map(|&area| self.boxes[area].0 + self.boxes[area].2 + ACROSS / 2).collect();
            gaps.extend(row.first().and_then(|&area| self.boxes[area].0.checked_sub(2)));
            let Some(&gap) = gaps.iter().min_by_key(|gap| gap.abs_diff(x) + gap.abs_diff(middle(to))) else { continue };
            turn(&mut way, &mut x, gap, self.boxes[row[0]].1 - DOWN + lane);
        }
        turn(&mut way, &mut x, middle(to), self.boxes[to].1 - DOWN + lane);
        way.push((x, self.boxes[to].1 - 1));
        way
    }
}

/// Goes along a line and tells for every cell in which directions it leaves it.
pub fn walk(way: &[Point], mut step: impl FnMut(Point, u8)) {
    for pair in way.windows(2) {
        let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
        if ax == bx {
            for y in ay..=by {
                step((ax, y), if y > ay { UP } else { 0 } | if y < by { BELOW } else { 0 });
            }
        } else {
            for x in ax.min(bx)..=ax.max(bx) {
                step((x, ay), if x > ax.min(bx) { LEFT } else { 0 } | if x < ax.max(bx) { RIGHT } else { 0 });
            }
        }
    }
    if let Some(&start) = way.first() {
        step(start, UP);
    }
}

pub fn sign(ways: u8) -> char {
    match ways {
        1..=3 => '│',
        12 | 4 | 8 => '─',
        5 => '╯',
        9 => '╰',
        6 => '╮',
        10 => '╭',
        7 => '┤',
        11 => '├',
        13 => '┴',
        14 => '┬',
        15 => '┼',
        _ => ' ',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(row: usize, uses: &[(usize, u32)]) -> Area {
        Area {
            title: String::new(),
            path: String::new(),
            about: String::new(),
            files: Vec::new(),
            uses: uses.to_vec(),
            used_by: Vec::new(),
            row,
            is_beside: false,
            is_file: false,
            is_folder: true,
        }
    }

    #[test]
    fn lines_never_cross_a_box() {
        for seed in 0..400usize {
            let count = 1 + seed % 14;
            let row = |i: usize| i * (1 + seed % 5) / count;
            let mut areas: Vec<Area> = (0..count)
                .map(|i| area(row(i), &(i + 1..count).filter(|to| (to * 7 + i * 3 + seed) % 3 == 0 && row(*to) > row(i)).map(|to| (to, 1)).collect::<Vec<_>>()))
                .collect();
            for from in 0..count {
                for (to, weight) in areas[from].uses.clone() {
                    areas[to].used_by.push((from, weight));
                }
            }
            let cols = 24 + seed * 7 % 160;
            let chart = Chart::new(&areas, cols, 20 + seed % 50);
            for (i, a) in chart.boxes.iter().enumerate() {
                assert!(a.0 + a.2 <= cols && a.1 + a.3 <= chart.tall, "{seed}");
                assert!(chart.boxes[..i].iter().all(|b| a.0 >= b.0 + b.2 || b.0 >= a.0 + a.2 || a.1 >= b.1 + b.3 || b.1 >= a.1 + a.3), "{seed}: two boxes in one place");
            }
            for line in &chart.lines {
                walk(&line.way, |(x, y), _| {
                    let hit = chart.boxes.iter().position(|a| (a.0..a.0 + a.2).contains(&x) && (a.1..a.1 + a.3).contains(&y));
                    assert_eq!(hit, None, "{seed}: from {} to {} at {x} {y}", line.from, line.to);
                });
                let end = line.way.last().unwrap();
                assert_eq!(end.1 + 1, chart.boxes[line.to].1);
            }
            assert_eq!(chart.lines.len(), areas.iter().map(|area| area.uses.len()).sum::<usize>());
        }
    }
}
