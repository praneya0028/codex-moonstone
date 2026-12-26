//! `/map`: the project as a graph. Every file is a dot, larger when many others need it, and a line ties it to every file it needs. Each
//! folder has a color. Point at a file and only its neighbors stay lit. Nothing moves unless you do something.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use crate::atlas::{self, Atlas, DATABASE, REST};
use crate::color::Theme;
use crate::glass::{self, Area, CHANGED, CHOSEN, Drawing, FOLDERS};
use crate::grid::*;
use crate::keys;
use crate::screen::Screen;

/// A smaller window has no room for it.
pub const LEAST: (usize, usize) = (70, 20);
/// Columns for the words on the left, and where they start.
const WORDS: usize = 36;
const LEFT: usize = 3;
const OPENS_MS: i64 = 700;
/// Files with a dot at most. In a larger project these are the ones with the most lines to others.
const MOST_DOTS: usize = 1400;
const ROUNDS: usize = 240;
/// How much wider than tall the whole graph is.
const WIDE: f32 = 1.75;
const ZOOM: std::ops::RangeInclusive<f32> = 0.7..=14.0;
const LONGEST: usize = 40;
/// Rows from the middle of the graph to its edge in a usual window.
const ROWS: f32 = 19.0;

type Point = (f32, f32);
type Drag = ((usize, usize), (usize, usize), bool);

/// What you want after looking around.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// Words for the input line. You send them yourself.
    Ask(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Pick {
    File(usize),
    Folder(usize),
}

struct Folder {
    name: String,
    /// The most needed first.
    files: Vec<usize>,
    color: u8,
}

struct Graph {
    atlas: Atlas,
    folders: Vec<Folder>,
    /// The folder of every file.
    home: Vec<usize>,
    /// What stands below its dot. Files with the same name have their folder with them.
    names: Vec<String>,
    /// Who needs whom, both ways.
    needs: Vec<Vec<usize>>,
    needed_by: Vec<Vec<usize>>,
    /// Where every file stands, or nothing when there are too many.
    places: Vec<Option<Point>>,
}

struct Open {
    since: i64,
    coming: Option<Receiver<Result<Graph, &'static str>>>,
    graph: Option<Graph>,
    trouble: Option<&'static str>,
    /// What is in the middle and how near it is, now and in a moment.
    view: (f32, f32, f32),
    wanted: (f32, f32, f32),
    at: i64,
    chosen: Option<Pick>,
    hover: Option<Pick>,
    words: String,
    /// Where the button went down, where the hand is now, and whether it moved.
    drag: Option<Drag>,
    /// Dots on the screen: column, row, radius in rows and whose they are. And words that can be clicked.
    seen: Vec<(f32, f32, f32, usize)>,
    names: Vec<(Area, Pick)>,
    size: (usize, usize),
    shape: f32,
    changed: usize,
    is_stale: bool,
    is_at_rest: bool,
}

#[derive(Default)]
pub struct Map {
    open: Option<Open>,
    pub still: bool,
}

/// Rows from the middle of a dot to its edge. The more lines it has, the larger it is.
fn radius(lines: usize) -> f32 {
    (0.13 + 0.085 * (lines as f32).sqrt()).min(0.85)
}

/// Those who need each other come close, everybody else keeps away, and nobody drifts off.
fn arrange(count: usize, links: &[(usize, usize)], home: &[usize]) -> Vec<Point> {
    let mut at: Vec<Point> = (0..count)
        .map(|i| {
            let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
            let far = ((i as f32 + 0.5) / count as f32).sqrt();
            (cos * far * WIDE, sin * far)
        })
        .collect();
    let mut degree = vec![0.0f32; count];
    for &(a, b) in links {
        degree[a] += 1.0;
        degree[b] += 1.0;
    }
    let folders = home.iter().max().map_or(0, |last| last + 1);
    let near = 1.3 / (count as f32).sqrt();
    for round in 0..ROUNDS {
        let heat = 0.09 * (1.0 - round as f32 / ROUNDS as f32) + 0.002;
        let mut push = vec![(0.0f32, 0.0f32); count];
        for a in 0..count {
            let (mut x, mut y) = (0.0, 0.0);
            for b in a + 1..count {
                let (dx, dy) = (at[a].0 - at[b].0, at[a].1 - at[b].1);
                let far = dx * dx + dy * dy + 1e-5;
                let force = near * near / far;
                (x, y) = (x + dx * force, y + dy * force);
                push[b].0 -= dx * force;
                push[b].1 -= dy * force;
            }
            push[a].0 += x;
            push[a].1 += y;
        }
        for &(a, b) in links {
            let (dx, dy) = (at[b].0 - at[a].0, at[b].1 - at[a].1);
            // Whoever everybody needs pulls nobody very hard, so the middle stays open.
            let force = 0.36 / degree[a].min(degree[b]).max(1.0).sqrt();
            push[a].0 += dx * force;
            push[a].1 += dy * force;
            push[b].0 -= dx * force;
            push[b].1 -= dy * force;
        }
        let mut middles = vec![(0.0f32, 0.0f32, 0.0f32); folders];
        for (i, folder) in home.iter().enumerate() {
            let middle = &mut middles[*folder];
            *middle = (middle.0 + at[i].0, middle.1 + at[i].1, middle.2 + 1.0);
        }
        for (i, place) in at.iter_mut().enumerate() {
            let middle = middles[home[i]];
            let (mut x, mut y) = push[i];
            // A folder stays together, and all of them around the middle.
            x += (middle.0 / middle.2 - place.0) * 0.16 - place.0 * 0.035;
            y += (middle.1 / middle.2 - place.1) * 0.16 - place.1 * 0.035 * WIDE;
            let long = (x * x + y * y).sqrt().max(1e-6);
            let step = long.min(heat) / long;
            *place = (place.0 + x * step, place.1 + y * step);
        }
    }
    // The same size for every project. A single file far out does not make the rest small.
    let middle = at.iter().fold((0.0, 0.0), |sum, at| (sum.0 + at.0 / count as f32, sum.1 + at.1 / count as f32));
    let mut reach: Vec<f32> = at.iter().map(|at| ((at.0 - middle.0) / WIDE).abs().max((at.1 - middle.1).abs())).collect();
    reach.sort_by(f32::total_cmp);
    let far = reach[(count - 1) * 97 / 100].max(0.05) * (1.0 + 2.0 / count as f32);
    let mut at: Vec<Point> = at.iter().map(|at| ((at.0 - middle.0) / far, (at.1 - middle.1) / far)).collect();
    // No dot lies on another one.
    let size: Vec<f32> = degree.iter().map(|lines| radius(*lines as usize) / ROWS + 0.008).collect();
    for _ in 0..(80_000_000 / (count * count)).clamp(40, 600) {
        for a in 0..count {
            for b in a + 1..count {
                let (dx, dy) = (at[b].0 - at[a].0, at[b].1 - at[a].1);
                let (far, least) = ((dx * dx + dy * dy).sqrt(), size[a] + size[b]);
                if far < least {
                    let (x, y) = if far > 1e-4 { (dx / far, dy / far) } else { (1.0, 0.0) };
                    let by = (least - far) / 2.0;
                    at[a] = (at[a].0 - x * by, at[a].1 - y * by);
                    at[b] = (at[b].0 + x * by, at[b].1 + y * by);
                }
            }
        }
    }
    at
}

impl Graph {
    fn new(atlas: Atlas) -> Graph {
        let count = atlas.nodes.len();
        let mut folders: Vec<Folder> = Vec::new();
        let mut home = vec![0; count];
        for (i, node) in atlas.nodes.iter().enumerate() {
            let name = match () {
                _ if node.is_table => DATABASE,
                // Every file of a small project is a group of its own.
                _ if atlas.is_small => node.name.rsplit_once('/').map_or(atlas.name.as_str(), |(folder, _)| folder),
                _ => atlas.groups[node.group].name.as_str(),
            };
            let at = folders.iter().position(|folder| folder.name == name).unwrap_or_else(|| {
                folders.push(Folder { name: name.into(), files: Vec::new(), color: 0 });
                folders.len() - 1
            });
            folders[at].files.push(i);
        }
        folders.sort_by_key(|folder| (folder.name == REST, std::cmp::Reverse(folder.files.len())));
        for (i, folder) in folders.iter_mut().enumerate() {
            folder.color = FOLDERS.clone().nth(i).unwrap_or(0);
            folder.files.sort_by_key(|&file| std::cmp::Reverse(atlas.nodes[file].used));
            folder.files.iter().for_each(|&file| home[file] = i);
        }
        let (mut needs, mut needed_by) = (vec![Vec::new(); count], vec![Vec::new(); count]);
        for &(a, b) in atlas.links.iter().filter(|(a, b)| a != b) {
            needs[a].push(b);
            needed_by[b].push(a);
        }
        let mut order: Vec<usize> = (0..count).collect();
        order.sort_by_key(|&file| std::cmp::Reverse(needs[file].len() + needed_by[file].len()));
        order.truncate(MOST_DOTS);
        let mut place = vec![usize::MAX; count];
        order.iter().enumerate().for_each(|(i, &file)| place[file] = i);
        let links: Vec<(usize, usize)> = atlas.links.iter().map(|&(a, b)| (place[a], place[b])).filter(|(a, b)| a != b && *a < usize::MAX && *b < usize::MAX).collect();
        let homes: Vec<usize> = order.iter().map(|&file| home[file]).collect();
        let at = arrange(order.len(), &links, &homes);
        let mut places = vec![None; count];
        order.iter().zip(at).for_each(|(&file, at)| places[file] = Some(at));
        let short: Vec<String> = atlas.nodes.iter().map(|node| node.name.rsplit('/').next().unwrap_or_default().to_string()).collect();
        let mut often: HashMap<&str, usize> = HashMap::new();
        short.iter().for_each(|name| *often.entry(name).or_default() += 1);
        let names = atlas.nodes.iter().zip(&short).map(|(node, name)| if often[name.as_str()] > 1 { tail(&node.name) } else { name.clone() }).collect();
        Graph { atlas, folders, home, names, needs, needed_by, places }
    }

    fn lines(&self, file: usize) -> usize {
        self.needs[file].len() + self.needed_by[file].len()
    }
}

impl Map {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn show(&mut self, folder: PathBuf, now: i64) {
        let (send, coming) = channel();
        std::thread::spawn(move || {
            let read = std::panic::catch_unwind(|| atlas::read(&folder).map(Graph::new));
            // Whoever closes the map does not wait for it.
            drop(send.send(read.unwrap_or(Err("This project cannot be read"))));
        });
        self.open = Some(Open {
            since: now,
            coming: Some(coming),
            graph: None,
            trouble: None,
            view: (0.0, 0.0, 1.0),
            wanted: (0.0, 0.0, 1.0),
            at: now,
            chosen: None,
            hover: None,
            words: String::new(),
            drag: None,
            seen: Vec::new(),
            names: Vec::new(),
            size: (0, 0),
            shape: 2.0,
            changed: 0,
            is_stale: true,
            is_at_rest: false,
        });
    }

    pub fn shut(&mut self) {
        self.open = None;
    }

    pub fn is_moving(&self, _now: i64) -> bool {
        self.open.as_ref().is_some_and(|open| open.coming.is_some() || open.is_stale || !open.is_at_rest)
    }

    /// Takes every key while it is open.
    pub fn handle(&mut self, input: &[u8], _now: i64) -> Option<Wish> {
        for part in keys::letters(input) {
            let open = self.open.as_mut()?;
            if keys::is_interrupt(part) {
                self.open = None;
                return None;
            }
            if keys::is_escape(part) {
                // One step back, and out in the end.
                if !open.words.is_empty() {
                    open.words.clear();
                } else if open.chosen.is_some() {
                    open.chosen = None;
                } else if open.wanted != (0.0, 0.0, 1.0) {
                    open.wanted = (0.0, 0.0, 1.0);
                } else {
                    self.open = None;
                    return None;
                }
                open.is_stale = true;
                continue;
            }
            if let Some(mouse) = keys::mouse(part) {
                open.mouse(mouse);
                continue;
            }
            if keys::is_enter(part) {
                open.is_stale = true;
                if let Some(found) = open.best() {
                    open.choose(Some(found));
                    open.go_to(found);
                    open.words.clear();
                } else if open.words.is_empty()
                    && let Some(question) = open.question()
                {
                    self.open = None;
                    return Some(Wish::Ask(question));
                }
                continue;
            }
            if keys::is_passive(part) {
                continue;
            }
            open.is_stale = true;
            let step = 0.3 / open.wanted.2;
            match part {
                b"\x7f" | b"\x1b[127u" => drop(open.words.pop()),
                b"\t" => open.next(1),
                b"\x1b[Z" => open.next(-1),
                part if keys::is_arrow(part, b'C') => open.wanted.0 += step,
                part if keys::is_arrow(part, b'D') => open.wanted.0 -= step,
                part if keys::is_arrow(part, b'A') => open.wanted.1 -= step,
                part if keys::is_arrow(part, b'B') => open.wanted.1 += step,
                b"+" | b"=" => open.near(1.3, None),
                b"-" => open.near(1.0 / 1.3, None),
                part => {
                    if let Some(ch) = std::str::from_utf8(part).ok().and_then(|text| text.chars().next()).filter(|ch| !ch.is_control())
                        && open.words.chars().count() < LONGEST
                    {
                        open.words.push(ch);
                    }
                }
            }
        }
        None
    }

    /// Draws the words into the canvas, and returns the graph when it is time for a new picture of it. `changed` are the files that
    /// Codex has changed in this turn.
    pub fn paint(&mut self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme, shape: f32, changed: &[String], (now, pace): (i64, i64)) -> Option<Drawing> {
        let still = self.still;
        let open = self.open.as_mut()?;
        let size = (canvas.cols, canvas.rows);
        if size.0 < LEAST.0 || size.1 < LEAST.1 {
            self.open = None;
            return None;
        }
        canvas.cells.fill(Cell::default());
        if let Some(coming) = &open.coming {
            match coming.try_recv() {
                Ok(Ok(graph)) => (open.graph, open.coming, open.since, open.is_stale) = (Some(graph), None, now, true),
                Ok(Err(trouble)) => (open.trouble, open.coming) = (Some(trouble), None),
                Err(TryRecvError::Disconnected) => (open.trouble, open.coming) = (Some("This project cannot be read"), None),
                Err(TryRecvError::Empty) => {}
            }
        }
        let is_new = (open.size, open.shape, open.changed) != (size, shape, changed.len());
        (open.size, open.shape, open.changed) = (size, shape, changed.len());
        let mut drawing = None;
        if is_new || (open.is_stale || !open.is_at_rest) && now - open.at >= pace {
            let passed = (now - open.at).clamp(0, 120) as f32 / 1000.0;
            let haste = if still { 1.0 } else { 1.0 - (-passed * 13.0).exp() };
            let near = |old: f32, new: f32, least: f32| if (new - old).abs() < least { new } else { old + (new - old) * haste };
            let least = 0.004 / open.view.2;
            open.view = (near(open.view.0, open.wanted.0, least), near(open.view.1, open.wanted.1, least), near(open.view.2, open.wanted.2, open.wanted.2 * 0.004));
            let start = if still { 1.0 } else { ((now - open.since) as f32 / OPENS_MS as f32).min(1.0) };
            open.is_at_rest = !open.is_stale && open.view == open.wanted && (start >= 1.0 || open.graph.is_none());
            (open.at, open.is_stale) = (now, false);
            drawing = Some(open.draw(changed, 1.0 - (1.0 - start).powi(3)));
        }
        open.write(canvas, screen, theme, changed);
        drawing
    }
}

impl Open {
    /// Columns that belong to the graph start here.
    fn unit(&self) -> (f32, f32, f32) {
        let (cols, rows) = (self.size.0 as f32, self.size.1 as f32);
        let first = (WORDS + LEFT + 1) as f32;
        let unit = ((rows - 5.0) / 2.0).min((cols - first - 4.0) / 2.0 / (WIDE * self.shape));
        ((first + cols) / 2.0, (rows - 2.0) / 2.0, unit)
    }

    /// Where a place of the graph is on the screen.
    fn see(&self, (x, y): Point) -> Point {
        let (cx, cy, unit) = self.unit();
        (cx + (x - self.view.0) * unit * self.view.2 * self.shape, cy + (y - self.view.1) * unit * self.view.2)
    }

    /// Nearer or further. What is under your hand stays there.
    fn near(&mut self, by: f32, hand: Option<(usize, usize)>) {
        let (cx, cy, unit) = self.unit();
        let old = self.wanted.2;
        self.wanted.2 = (old * by).clamp(*ZOOM.start(), *ZOOM.end());
        if let Some((x, y)) = hand {
            let gain = 1.0 / old - 1.0 / self.wanted.2;
            self.wanted.0 += (x as f32 + 0.5 - cx) / (unit * self.shape) * gain;
            self.wanted.1 += (y as f32 + 0.5 - cy) / unit * gain;
        }
        self.keep_near();
    }

    /// Nobody gets lost in the empty space around it.
    fn keep_near(&mut self) {
        self.wanted.0 = self.wanted.0.clamp(-WIDE, WIDE);
        self.wanted.1 = self.wanted.1.clamp(-1.0, 1.0);
    }

    /// Goes where all of it is in sight: a file with its neighbors, or a folder.
    fn go_to(&mut self, pick: Pick) {
        let Some(graph) = &self.graph else { return };
        let files = match pick {
            Pick::File(file) => [&[file], &graph.needs[file][..], &graph.needed_by[file]].concat(),
            Pick::Folder(at) => graph.folders[at].files.clone(),
        };
        let at: Vec<Point> = files.into_iter().filter_map(|file| graph.places[file]).collect();
        if at.is_empty() {
            return;
        }
        let edge = |by: fn(f32, f32) -> f32| at.iter().copied().reduce(|a, b| (by(a.0, b.0), by(a.1, b.1))).unwrap_or_default();
        let (low, high) = (edge(f32::min), edge(f32::max));
        let zoom = (WIDE * 1.8 / (high.0 - low.0).max(0.01)).min(1.7 / (high.1 - low.1).max(0.01));
        self.wanted = ((low.0 + high.0) / 2.0, (low.1 + high.1) / 2.0, zoom.clamp(1.0, 3.0));
    }

    fn choose(&mut self, pick: Option<Pick>) {
        (self.chosen, self.hover) = (pick, None);
    }

    fn next(&mut self, by: isize) {
        let Some(count) = self.graph.as_ref().map(|graph| graph.folders.len() as isize) else { return };
        let at = if let Some(Pick::Folder(at)) = self.chosen {
            at as isize
        } else if by > 0 {
            -1
        } else {
            count
        };
        let folder = Pick::Folder((at + by).rem_euclid(count) as usize);
        self.choose(Some(folder));
        self.go_to(folder);
    }

    fn mouse(&mut self, mouse: keys::Mouse) {
        let at = (mouse.x, mouse.y);
        if let Some(up) = mouse.wheel() {
            self.is_stale = true;
            return self.near(if up { 1.22 } else { 1.0 / 1.22 }, Some(at));
        }
        if mouse.is_left_down() {
            self.drag = Some((at, at, false));
        } else if mouse.is_left_up() {
            if let Some((_, _, false)) = self.drag.take() {
                // A click on nothing shows the whole project again.
                let pick = self.under(at);
                self.choose(pick.filter(|pick| self.chosen != Some(*pick)));
                self.is_stale = true;
            }
        } else if let Some((from, last, has_moved)) = self.drag {
            let (_, _, unit) = self.unit();
            let has_moved = has_moved || from.0.abs_diff(at.0) > 1 || from.1.abs_diff(at.1) > 0;
            if has_moved {
                self.wanted.0 -= (at.0 as f32 - last.0 as f32) / (unit * self.wanted.2 * self.shape);
                self.wanted.1 -= (at.1 as f32 - last.1 as f32) / (unit * self.wanted.2);
                self.keep_near();
                self.is_stale = true;
            }
            self.drag = Some((from, at, has_moved));
        }
        let hover = self.under(at);
        self.is_stale |= hover != self.hover;
        self.hover = hover;
    }

    /// What is at this place: a dot, a name or the nearest dot.
    fn under(&self, (x, y): (usize, usize)) -> Option<Pick> {
        let is_in = |&(left, top, wide, tall): &Area| (left..left + wide).contains(&x) && (top..top + tall).contains(&y);
        let far = |&&(cx, cy, r, _): &&(f32, f32, f32, usize)| (((x as f32 + 0.5 - cx) / self.shape).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() - r;
        let near = self.seen.iter().filter(|spot| far(spot) < 0.75 && x > WORDS + LEFT).min_by(|a, b| far(a).total_cmp(&far(b)));
        let is_on = near.is_some_and(|spot| far(&spot) < -0.1);
        let name = self.names.iter().find(|(area, _)| !is_on && is_in(area)).map(|name| name.1);
        name.or(near.map(|spot| Pick::File(spot.3)))
    }

    fn fits(&self, name: &str) -> bool {
        !self.words.is_empty() && name.to_lowercase().contains(&self.words.to_lowercase())
    }

    /// What you typed: a file or a folder with exactly this name first, and then the file most others need.
    fn best(&self) -> Option<Pick> {
        let graph = self.graph.as_ref().filter(|_| !self.words.is_empty())?;
        let words = self.words.to_lowercase();
        let last = |name: &str| name.rsplit('/').next().unwrap_or_default().to_lowercase();
        let is_it = |name: &str| last(name) == words || last(name).split('.').next() == Some(&words);
        let nodes = &graph.atlas.nodes;
        let folder = || (0..graph.folders.len()).filter(|&at| self.fits(&graph.folders[at].name)).min_by_key(|&at| !is_it(&graph.folders[at].name)).map(Pick::Folder);
        let file = (0..nodes.len()).filter(|&file| self.fits(&nodes[file].name)).max_by_key(|&file| (is_it(&nodes[file].name), nodes[file].used));
        match file {
            Some(file) if is_it(&nodes[file].name) => Some(Pick::File(file)),
            _ => folder().or(file.map(Pick::File)),
        }
    }

    /// A good question about what you look at.
    fn question(&self) -> Option<String> {
        let graph = self.graph.as_ref()?;
        let nodes = &graph.atlas.nodes;
        let names = |files: &[usize], most: usize| files.iter().take(most).map(|&file| nodes[file].name.as_str()).collect::<Vec<_>>().join(", ");
        Some(match self.chosen {
            None => {
                let parts: Vec<&str> = graph.folders.iter().take(6).map(|folder| folder.name.as_str()).collect();
                let hubs = self.hubs(5);
                let start = if hubs.is_empty() { String::new() } else { format!(". The files most others need are {}", names(&hubs, 5)) };
                format!("Explain how this project works: what its main parts do ({}), how data flows between them and where to start reading{start}", parts.join(", "))
            }
            Some(Pick::Folder(at)) if graph.folders[at].name == DATABASE => {
                "Explain the database of this project: what each table is for, how they belong together and who writes to them".into()
            }
            Some(Pick::Folder(at)) => format!("Explain what {} does and how it is built. Its main files are {}", graph.folders[at].name, names(&graph.folders[at].files, 4)),
            Some(Pick::File(file)) => {
                let list = |start: &str, files: &[usize]| if files.is_empty() { String::new() } else { format!(". {start} {}", names(files, 4)) };
                format!("Explain what {} does and how it works{}{}", nodes[file].name, list("It needs", &graph.needs[file]), list("It is needed by", &graph.needed_by[file]))
            }
        })
    }

    /// The files most others need.
    fn hubs(&self, most: usize) -> Vec<usize> {
        let Some(graph) = &self.graph else { return Vec::new() };
        let nodes = &graph.atlas.nodes;
        let mut hubs: Vec<usize> = (0..nodes.len()).filter(|&file| nodes[file].used > 0 && !nodes[file].is_table).collect();
        hubs.sort_by_key(|&file| std::cmp::Reverse(nodes[file].used));
        hubs.truncate(most);
        hubs
    }

    /// Which files stay lit. All of them when you point at nothing.
    fn lit(&self) -> Option<Vec<bool>> {
        let graph = self.graph.as_ref()?;
        let mut lit = vec![false; graph.places.len()];
        match self.hover.or(self.chosen) {
            _ if !self.words.is_empty() => {
                graph.atlas.nodes.iter().enumerate().for_each(|(i, node)| lit[i] = self.fits(&node.name) || self.fits(&graph.folders[graph.home[i]].name))
            }
            Some(Pick::File(file)) => [file].iter().chain(&graph.needs[file]).chain(&graph.needed_by[file]).for_each(|&file| lit[file] = true),
            Some(Pick::Folder(at)) => graph.folders[at].files.iter().for_each(|&file| lit[file] = true),
            None => return None,
        }
        Some(lit)
    }

    fn draw(&mut self, changed: &[String], start: f32) -> Drawing {
        let mut seen = Vec::new();
        let mut drawing = Drawing { is_at_rest: self.is_at_rest, ..Drawing::default() };
        let Some(graph) = &self.graph else {
            self.seen.clear();
            return drawing;
        };
        let lit = self.lit();
        let one = if let Some(Pick::File(file)) = self.hover.or(self.chosen).filter(|_| self.words.is_empty()) { Some(file) } else { None };
        let is_lit = |file: usize| lit.as_ref().is_none_or(|lit| lit[file]);
        // It unfolds from its middle.
        let place = |file: usize| graph.places[file].map(|(x, y)| self.see((x * (0.25 + 0.75 * start), y * (0.25 + 0.75 * start))));
        let (cols, rows) = (self.size.0 as f32, self.size.1 as f32);
        let first = (WORDS + LEFT + 1) as f32;
        let is_near = |(x, y): Point| x > first && x < cols + 4.0 && y > -3.0 && y < rows - 1.0;
        // With many lines each one is fainter.
        let faint = (0.5 / (1.0 + graph.atlas.links.len() as f32 / 500.0).sqrt()).max(0.13) * self.view.2.sqrt().clamp(1.0, 1.8);
        for &(a, b) in &graph.atlas.links {
            let (Some(from), Some(to)) = (place(a), place(b)) else { continue };
            if !is_near(from) && !is_near(to) {
                continue;
            }
            let is_own = one.is_some_and(|one| a == one || b == one);
            let light = if is_own {
                0.9
            } else if one.is_some() {
                0.05
            } else if is_lit(a) && is_lit(b) {
                faint
            } else {
                0.05
            };
            drawing.lines.push((from, to, if is_own { CHOSEN } else { 0 }, light * start));
        }
        let grow = self.view.2.powf(0.55);
        for (file, node) in graph.atlas.nodes.iter().enumerate() {
            let Some((x, y)) = place(file).filter(|at| is_near(*at)) else { continue };
            let r = (radius(graph.lines(file)) * grow).min(1.7);
            let is_changed = changed.iter().any(|name| node.name == *name || node.name.ends_with(&format!("/{name}")) || name.ends_with(&format!("/{}", node.name)));
            let color = if one == Some(file) {
                CHOSEN
            } else if is_changed {
                CHANGED
            } else {
                graph.folders[graph.home[file]].color
            };
            drawing.dots.push(((x, y), if is_changed || one == Some(file) { r * 1.25 } else { r }, color, if is_lit(file) || is_changed { 1.0 } else { 0.16 }));
            seen.push((x, y, r, file));
        }
        // Lines end where the words begin, and never run below them.
        for (from, to, ..) in &mut drawing.lines {
            for (a, b) in [(*from, true), (*to, false)] {
                let other = if b { *to } else { *from };
                if a.0 < first && other.0 > first {
                    let cut = (first, a.1 + (other.1 - a.1) * (first - a.0) / (other.0 - a.0));
                    if b { *from = cut } else { *to = cut }
                }
            }
        }
        self.seen = seen;
        drawing
    }

    fn write(&mut self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme, changed: &[String]) {
        let (cols, rows) = self.size;
        let palette = &theme.palette;
        let plain = Cell::default();
        let (quiet, strong, key) = (plain.fg(palette.soft), plain.at(BOLD), plain.fg(palette.menu));
        let colors = glass::colors(theme);
        let mut put = |x: usize, y: usize, text: &str, style: Cell, room: usize| -> usize {
            if y >= rows || x >= cols {
                return 0;
            }
            let cells: Vec<Cell> = screen.cells(text).into_iter().map(|cell| Cell { fg: style.fg, at: style.at, bg: style.bg, ..cell }).collect();
            let cells = cut(&cells, room.min(cols - x), quiet);
            canvas.cells[y * cols + x..y * cols + x + cells.len()].copy_from_slice(&cells);
            cells.len()
        };
        let mut names: Vec<(Area, Pick)> = Vec::new();
        let hubs = self.hubs(8);
        let Some(graph) = &self.graph else {
            let text = self.trouble.unwrap_or("Reading your project…");
            put((WORDS + cols).saturating_sub(text.chars().count()) / 2, rows / 2, text, strong, cols);
            put(LEFT, rows - 2, "Esc back", quiet, WORDS);
            self.names.clear();
            return;
        };
        let nodes = &graph.atlas.nodes;
        let pick = self.hover.or(self.chosen);
        let lit = self.lit();

        // Names below the dots: of what is lit, or of those with the most lines. The closer you are, the more of them.
        let most = if lit.is_some() { 40 } else { (12.0 * self.view.2.powf(1.6)) as usize };
        let mut named_ones: Vec<&(f32, f32, f32, usize)> = self.seen.iter().filter(|spot| lit.as_ref().is_none_or(|lit| lit[spot.3])).collect();
        let one = if let Some(Pick::File(file)) = pick { Some(file) } else { None };
        named_ones.sort_by_key(|spot| (Some(spot.3) != one, std::cmp::Reverse(graph.lines(spot.3)), spot.3));
        let mut taken: Vec<Area> = vec![(0, 0, WORDS + LEFT + 1, rows), (0, rows - 2, cols, 2)];
        // Large dots are not written over either.
        let cover = |&(x, y, r, _): &(f32, f32, f32, usize)| {
            let (left, top) = ((x - r).max(0.0) as usize, (y - r * 0.6).max(0.0) as usize);
            (left, top, ((x + r).max(0.0) as usize + 1).saturating_sub(left), ((y + r * 0.6).max(0.0) as usize + 1).saturating_sub(top))
        };
        taken.extend(self.seen.iter().filter(|spot| spot.2 > 0.6 && lit.as_ref().is_none_or(|lit| lit[spot.3])).map(cover));
        let is_free = |taken: &[Area], (left, top, wide, tall): Area| {
            left + wide < cols && top + tall < rows && taken.iter().all(|&(x, y, w, h)| left > x + w || x > left + wide || top >= y + h || y >= top + tall)
        };
        for &&(x, y, r, file) in named_ones.iter().take(most) {
            let name = &graph.names[file];
            let wide = name.chars().count();
            let (left, top) = (x - wide as f32 / 2.0, (y + r).ceil());
            // What you point at always has its name.
            let others = if one == Some(file) { &taken[..2] } else { &taken[..] };
            if left < 0.0 || top < 0.0 || !is_free(others, (left as usize, top as usize, wide, 1)) {
                continue;
            }
            let area = (left as usize, top as usize, wide, 1);
            taken.push(area);
            put(
                area.0,
                area.1,
                name,
                if one == Some(file) {
                    key.at(BOLD)
                } else if lit.is_some() {
                    plain
                } else {
                    quiet
                },
                wide,
            );
            names.push((area, Pick::File(file)));
        }

        // The words on the left.
        let last = rows.saturating_sub(4);
        let number = |count: usize| if count < 10_000 { count.to_string() } else { format!("{}k", count / 1000) };
        let several = |count: usize, one: &str, many: &str| format!("{} {}", number(count), if count == 1 { one } else { many });
        let mut y = 1;
        let list = |put: &mut dyn FnMut(usize, usize, &str, Cell, usize) -> usize, names: &mut Vec<(Area, Pick)>, y: &mut usize, title: &str, files: &[usize], most: usize| {
            if files.is_empty() || *y + 1 >= last {
                return;
            }
            put(LEFT, *y, title, quiet, WORDS);
            *y += 1;
            for &file in files.iter().take(last.saturating_sub(*y).min(most)) {
                let is_table = nodes[file].is_table;
                put(LEFT, *y, if is_table { "▪" } else { "●" }, plain.fg(colors[graph.folders[graph.home[file]].color as usize]), 1);
                put(LEFT + 2, *y, &graph.names[file], if pick == Some(Pick::File(file)) { key.at(BOLD) } else { plain }, WORDS - 3);
                names.push(((LEFT, *y, WORDS, 1), Pick::File(file)));
                *y += 1;
            }
            if files.len() > most.min(last.saturating_sub(*y) + most) {
                put(LEFT + 2, *y, &format!("and {} more", files.len() - most), quiet, WORDS - 3);
                *y += 1;
            }
            *y += 1;
        };
        match self.chosen.or(self.hover.filter(|pick| matches!(pick, Pick::File(_)))) {
            Some(Pick::File(file)) => {
                put(LEFT, y, &graph.names[file], key.at(BOLD), WORDS);
                put(LEFT, y + 1, &if nodes[file].is_table { "a table of the database".into() } else { graph.folders[graph.home[file]].name.clone() }, quiet, WORDS);
                y += 3;
                let room = (last.saturating_sub(y + 4) / 2).clamp(3, 12);
                list(&mut put, &mut names, &mut y, &format!("NEEDS {}", several(graph.needs[file].len(), "FILE", "FILES")), &graph.needs[file], room);
                list(&mut put, &mut names, &mut y, &format!("NEEDED BY {}", several(graph.needed_by[file].len(), "FILE", "FILES")), &graph.needed_by[file], room);
                if graph.lines(file) == 0 {
                    put(LEFT, y, "It stands alone. Nobody needs it.", quiet, WORDS);
                }
            }
            Some(Pick::Folder(at)) => {
                let folder = &graph.folders[at];
                put(LEFT, y, &folder.name, key.at(BOLD), WORDS);
                put(
                    LEFT,
                    y + 1,
                    &if folder.name == DATABASE { several(folder.files.len(), "table", "tables") } else { several(folder.files.len(), "file", "files") },
                    quiet,
                    WORDS,
                );
                y += 3;
                let room = last.saturating_sub(y + 2).clamp(1, 20);
                list(&mut put, &mut names, &mut y, if folder.name == DATABASE { "TABLES" } else { "MOST NEEDED FIRST" }, &folder.files, room);
            }
            None => {
                let atlas = &graph.atlas;
                put(LEFT, y, &atlas.name, strong, WORDS);
                put(LEFT, y + 1, &format!("{} · {} lines of code", several(atlas.files, "file", "files"), number(atlas.lines)), quiet, WORDS);
                y += 3;
                put(LEFT, y, "FOLDERS", quiet, WORDS);
                y += 1;
                let room = (last.saturating_sub(y) * 3 / 5).clamp(2, 12);
                for (i, folder) in graph.folders.iter().enumerate().take(room) {
                    let count = number(folder.files.len());
                    put(LEFT, y, "●", plain.fg(colors[folder.color as usize]), 1);
                    put(LEFT + 2, y, &folder.name, if pick == Some(Pick::Folder(i)) { key.at(BOLD) } else { plain }, WORDS - 4 - count.len());
                    put(LEFT + WORDS - 1 - count.len(), y, &count, quiet, count.len());
                    names.push(((LEFT, y, WORDS, 1), Pick::Folder(i)));
                    y += 1;
                }
                if graph.folders.len() > room {
                    put(LEFT + 2, y, &format!("and {} more", graph.folders.len() - room), quiet, WORDS - 3);
                    y += 1;
                }
                y += 1;
                if y + 3 < last {
                    list(&mut put, &mut names, &mut y, "MOST NEEDED FILES", &hubs, 8);
                }
            }
        }
        if !changed.is_empty() {
            put(LEFT, rows - 4, &format!("● {} changed by Codex", several(changed.len(), "file", "files")), plain.fg(colors[CHANGED as usize]), WORDS);
        }
        let mut x = LEFT;
        if self.words.is_empty() {
            let ask = if self.chosen.is_some() { "ask Codex about it" } else { "ask Codex to explain it all" };
            for (name, about) in [
                ("wheel", "zoom"),
                ("drag", "move"),
                ("click", "keep it lit"),
                ("type", "find a file"),
                ("Enter", ask),
                ("Esc", if self.chosen.is_some() { "back" } else { "close" }),
            ] {
                if x + name.len() + about.len() + 4 > cols {
                    break;
                }
                x += put(x, rows - 2, name, key, 20) + 1;
                x += put(x, rows - 2, about, quiet, 30) + 3;
            }
        } else {
            x += put(x, rows - 2, "❯ ", key.at(BOLD), 2);
            x += put(x, rows - 2, &self.words, strong, LONGEST + 2);
            x += put(x, rows - 2, "▏", key, 1) + 2;
            put(x, rows - 2, if self.best().is_some() { "Enter goes there · Esc clears" } else { "Nothing has that name" }, quiet, 40);
        }
        self.names = names;
    }
}

/// A file with its folder.
fn tail(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    parts[parts.len().saturating_sub(2)..].join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(folder: &str) -> Map {
        let mut map = Map::default();
        map.show(folder.into(), 1_000);
        let (mut canvas, mut screen) = (Grid::new(160, 44), Screen::new(160, 44));
        for i in 0..2000 {
            map.paint(&mut canvas, &mut screen, &Theme::named(""), 2.0, &[], (1_000 + i, 50));
            if map.open.as_ref().unwrap().coming.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        map
    }

    fn words(map: &mut Map, now: i64) -> String {
        let (mut canvas, mut screen) = (Grid::new(160, 44), Screen::new(160, 44));
        map.paint(&mut canvas, &mut screen, &Theme::named(""), 2.0, &["src/map.rs".into()], (now, 50));
        (0..44).map(|y| screen.text(canvas.row(y)) + "\n").collect()
    }

    fn settle(map: &mut Map, from: i64) -> String {
        for i in 0..60 {
            words(map, from + i * 60);
        }
        assert!(!map.is_moving(0), "it never rests");
        words(map, from + 3_600)
    }

    #[test]
    fn shows_this_very_project_and_rests() {
        let mut map = map(env!("CARGO_MANIFEST_DIR"));
        let text = settle(&mut map, 10_000);
        for wanted in ["FOLDERS", "src", "MOST NEEDED FILES", "grid.rs", "1 file changed by Codex", "ask Codex"] {
            assert!(text.contains(wanted), "{wanted}\n{text}");
        }
        // Through the folders, to a file by its name, and back out.
        assert_eq!(map.handle(b"\t", 0), None);
        assert!(settle(&mut map, 20_000).contains("MOST NEEDED FIRST"));
        map.handle(b"\x1b", 0);
        assert!(settle(&mut map, 30_000).contains("FOLDERS") && map.is_open());
        map.handle(b"grid", 0);
        assert!(words(&mut map, 40_000).contains("Enter goes there"));
        assert_eq!(map.handle(b"\r", 0), None);
        let text = settle(&mut map, 50_000);
        assert!(text.contains("NEEDS 1 FILE") && text.contains("NEEDED BY") && text.contains("color.rs"), "{text}");
        // Enter asks, and it is you who sends it.
        let Some(Wish::Ask(question)) = map.handle(b"\r", 0) else { panic!() };
        assert!(question.starts_with("Explain what src/grid.rs does") && question.contains("It needs src/color.rs") && !question.contains('\n') && !map.is_open());
    }

    #[test]
    fn the_mouse_points_moves_and_zooms() {
        let mut map = map(env!("CARGO_MANIFEST_DIR"));
        settle(&mut map, 10_000);
        let open = map.open.as_ref().unwrap();
        // A dot with some room around it.
        let room = |at: usize| {
            (0..open.seen.len())
                .filter(|other| *other != at)
                .map(|other| (open.seen[at].0 - open.seen[other].0).hypot((open.seen[at].1 - open.seen[other].1) * 2.0))
                .fold(f32::MAX, f32::min)
        };
        let best = (0..open.seen.len()).filter(|&at| open.seen[at].2 > 0.3).max_by(|a, b| room(*a).total_cmp(&room(*b))).unwrap();
        let (x, y, _, file) = open.seen[best];
        let at = format!("{};{}", x as usize + 1, y as usize + 1);
        map.handle(format!("\x1b[<35;{at}M").as_bytes(), 0);
        assert_eq!(map.open.as_ref().unwrap().hover, Some(Pick::File(file)));
        map.handle(format!("\x1b[<0;{at}M\x1b[<0;{at}m\x1b[<35;1;44M").as_bytes(), 0);
        assert_eq!(map.open.as_ref().unwrap().chosen, Some(Pick::File(file)));
        // What is under the hand stays there while you zoom.
        settle(&mut map, 20_000);
        map.handle(format!("\x1b[<64;{at}M\x1b[<64;{at}M").as_bytes(), 0);
        settle(&mut map, 30_000);
        let open = map.open.as_ref().unwrap();
        let now = open.seen.iter().find(|spot| spot.3 == file).unwrap();
        assert!(open.view.2 > 1.4 && (now.0 - x).abs() < 1.5 && (now.1 - y).abs() < 1.0, "{x} {y} {now:?}");
        // Dragging moves it and chooses nothing.
        let before = open.wanted;
        map.handle(b"\x1b[<0;100;20M\x1b[<32;120;24M\x1b[<0;120;24m", 0);
        let open = map.open.as_ref().unwrap();
        assert!(open.wanted.0 < before.0 && open.wanted.1 < before.1 && open.chosen == Some(Pick::File(file)));
    }

    #[test]
    fn survives_every_window_and_key() {
        let mut map = map(env!("CARGO_MANIFEST_DIR"));
        let theme = Theme::named("");
        for (i, size) in [(70, 20), (300, 90), (71, 100), (211, 21), (160, 44)].into_iter().enumerate() {
            let (mut canvas, mut screen) = (Grid::new(size.0, size.1), Screen::new(size.0, size.1));
            for (k, key) in
                [&b"\x1b[A"[..], b"\x1b[B", b"\x1b[C", b"\x1b[D", b"\x1b[Z", "é你🙏".as_bytes(), b"\x7f\x7f\x7f", b"\x1b[<65;1;1M\x1b[<35;60;10M", b"+++++++++", b"---------"]
                    .into_iter()
                    .enumerate()
            {
                assert_eq!(map.handle(key, 10_000), None);
                map.paint(&mut canvas, &mut screen, &theme, 2.0, &[], (10_000 + (i * 20 + k) as i64 * 100, 50));
                assert!(map.is_open());
            }
        }
        let (mut canvas, mut screen) = (Grid::new(69, 20), Screen::new(69, 20));
        map.paint(&mut canvas, &mut screen, &theme, 2.0, &[], (90_000, 50));
        assert!(!map.is_open());
    }

    #[test]
    fn large_and_tiny_projects_have_a_place_for_everybody() {
        for count in [1, 2, 7, 1400] {
            let links: Vec<(usize, usize)> = (1..count).map(|i| (i, i / 7)).collect();
            let home: Vec<usize> = (0..count).map(|i| i % 5).collect();
            let places = arrange(count, &links, &home);
            assert!(places.len() == count && places.iter().all(|(x, y)| x.is_finite() && y.is_finite() && x.abs() < 3.5 && y.abs() < 2.5));
        }
    }

    #[test]
    fn no_dot_lies_on_another_one() {
        // Everybody knows everybody, which pulls all of them into one place.
        let links: Vec<(usize, usize)> = (0..50).flat_map(|a| (0..a).filter(move |b| (a * 7 + b) % 3 > 0).map(move |b| (a, b))).collect();
        let places = arrange(50, &links, &[0; 50]);
        let lines = |at: usize| links.iter().filter(|(a, b)| *a == at || *b == at).count();
        for a in 0..50 {
            for b in 0..a {
                let far = ((places[a].0 - places[b].0).powi(2) + (places[a].1 - places[b].1).powi(2)).sqrt();
                assert!(far * ROWS > (radius(lines(a)) + radius(lines(b))) * 0.95, "{a} {b} {far}");
            }
        }
    }

    #[test]
    fn tells_when_there_is_nothing() {
        let mut map = map("/");
        assert!(words(&mut map, 3_000).contains("Open Codex in the folder of a project"));
        assert_eq!(map.handle(b"\r", 3_100), None);
        map.handle(b"\x1b", 3_200);
        assert!(!map.is_open());
    }
}
