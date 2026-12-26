//! `/map`: the project as a galaxy. Every folder is a cluster of stars, every file is a star, and light runs along the lines from those who
//! need something to what they need. You turn it with the mouse or the arrows, and a click takes you inside.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use crate::atlas::{self, Atlas, DATABASE};
use crate::color::{Color, Theme};
use crate::grid::*;
use crate::keys;
use crate::screen::Screen;
use crate::suit::FRAME_MS;
use crate::world::{Area, Drawing, Point, chance, ease, part};

/// A smaller window has no room for it.
pub const LEAST: (usize, usize) = (70, 20);
const LENS: f32 = 0.95;
/// Columns for the words on the left.
const WORDS: usize = 38;
const LEFT: usize = 3;
const START_MS: i64 = 1900;
/// It turns by itself until you leave it alone for this long.
const TURNS_MS: i64 = 25_000;
const FAR: f32 = 2.9;
const MOST_DRAWN: usize = 260;
const LONGEST: usize = 40;

/// Where the button went down, where the hand is now, and whether it moved.
type Drag = ((usize, usize), (usize, usize), bool);

/// What you want after looking around.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// Words for the input line. You send them yourself.
    Ask(String),
}

struct Sky {
    atlas: Atlas,
    /// Where every group stands and how far its stars reach.
    places: Vec<(Point, f32)>,
    /// Where every star is, seen from the middle of its group.
    stars: Vec<Point>,
}

struct Open {
    since: i64,
    coming: Option<Receiver<Result<Atlas, &'static str>>>,
    sky: Option<Sky>,
    trouble: Option<&'static str>,
    /// How it is turned now, and how it wants to be: around, up and how near.
    turn: (f32, f32, f32),
    wanted: (f32, f32, f32),
    /// What is in the middle.
    eye: Point,
    at: i64,
    clock: f32,
    touched_at: i64,
    focus: Option<usize>,
    hover: Option<usize>,
    words: String,
    /// The button is down.
    drag: Option<Drag>,
    /// Groups on the screen: column, row, how far they reach and who they are.
    seen: Vec<(f32, f32, f32, usize)>,
    names: Vec<(Area, usize)>,
    size: (usize, usize),
    is_stale: bool,
}

#[derive(Default)]
pub struct Map {
    open: Option<Open>,
    pub still: bool,
}

impl Sky {
    fn new(atlas: Atlas) -> Sky {
        let count = atlas.groups.len();
        let tau = std::f32::consts::TAU;
        // Evenly on a ball first. Then those who need each other come closer, and everybody else keeps away.
        let mut at: Vec<Point> = (0..count)
            .map(|i| {
                let y = 1.0 - (i as f32 + 0.5) / count as f32 * 2.0;
                let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
                let r = (1.0 - y * y).sqrt();
                (cos * r, y, sin * r)
            })
            .collect();
        let size: Vec<f32> = atlas
            .groups
            .iter()
            .map(|group| match atlas.is_small && group.name != DATABASE {
                // One file, larger when many need it.
                true => 0.035 + 0.022 * (1.0 + atlas.nodes[group.nodes[0]].used as f32).ln(),
                false => (0.068 * (group.nodes.len() as f32).cbrt() + 0.05).min(0.62),
            })
            .collect();
        let air = if atlas.is_small { 0.36 } else { 0.3 };
        for round in 0..260 {
            let heat = 0.05 * (1.0 - round as f32 / 260.0);
            let mut push = vec![(0.0f32, 0.0f32, 0.0f32); count];
            for a in 0..count {
                for b in a + 1..count {
                    let (dx, dy, dz) = (at[a].0 - at[b].0, at[a].1 - at[b].1, at[a].2 - at[b].2);
                    let far = (dx * dx + dy * dy + dz * dz).sqrt().max(0.01);
                    let force = (air + size[a] + size[b]).powi(2) / far.powi(2);
                    for (at, sign) in [(a, 1.0), (b, -1.0)] {
                        push[at].0 += dx / far * force * sign;
                        push[at].1 += dy / far * force * sign;
                        push[at].2 += dz / far * force * sign;
                    }
                }
                for &(b, threads) in &atlas.groups[a].uses {
                    let (dx, dy, dz) = (at[b].0 - at[a].0, at[b].1 - at[a].1, at[b].2 - at[a].2);
                    // Who knows everybody pulls nobody very hard, so the middle stays open.
                    let known = (atlas.groups[a].uses.len() + atlas.groups[a].used_by.len()).min(atlas.groups[b].uses.len() + atlas.groups[b].used_by.len());
                    let force = 0.22 * (1.0 + threads as f32).ln().min(4.0) / (1.0 + known as f32 / 4.0);
                    for (at, sign) in [(a, 1.0), (b, -1.0)] {
                        push[at].0 += dx * force * sign;
                        push[at].1 += dy * force * sign;
                        push[at].2 += dz * force * sign;
                    }
                }
            }
            for (at, push) in at.iter_mut().zip(push) {
                let long = (push.0.powi(2) + push.1.powi(2) + push.2.powi(2)).sqrt().max(1e-6);
                let step = heat.min(long * heat) / long;
                *at = ((at.0 + push.0 * step) * 0.998, (at.1 + push.1 * step) * 0.998, (at.2 + push.2 * step) * 0.998);
            }
        }
        // The whole galaxy has the same size for every project, wider than tall.
        let middle = at.iter().fold((0.0, 0.0, 0.0), |sum, at| (sum.0 + at.0 / count as f32, sum.1 + at.1 / count as f32, sum.2 + at.2 / count as f32));
        let reach = at.iter().map(|at| ((at.0 - middle.0).powi(2) + (at.1 - middle.1).powi(2) + (at.2 - middle.2).powi(2)).sqrt()).fold(0.01, f32::max);
        // A handful of stars stays close together.
        let wide = if count > 1 { 1.45 / reach * (count as f32 / 12.0).clamp(0.3, 1.0) } else { 0.0 };
        let places = at.iter().zip(&size).map(|(at, size)| (((at.0 - middle.0) * wide * 1.5, (at.1 - middle.1) * wide * 0.66, (at.2 - middle.2) * wide * 1.1), *size)).collect();
        let mut stars = vec![(0.0, 0.0, 0.0); atlas.nodes.len()];
        for (group, size) in atlas.groups.iter().zip(&size) {
            let count = group.nodes.len();
            for (i, &node) in group.nodes.iter().enumerate() {
                stars[node] = if group.name == DATABASE {
                    // A drum of tables.
                    let angle = i as f32 / 8.0 * tau;
                    let floor = (i / 8) as f32 - (count.div_ceil(8) as f32 - 1.0) / 2.0;
                    (angle.cos() * size * 0.9, floor * 0.09, angle.sin() * size * 0.9)
                } else {
                    // The most needed one is in the middle.
                    let far = if count == 1 { 0.0 } else { ((i as f32 + 0.4) / count as f32).cbrt() * size };
                    let y = 1.0 - (i as f32 + 0.5) / count as f32 * 2.0;
                    let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
                    let r = (1.0 - y * y).sqrt();
                    (cos * r * far, y * far, sin * r * far)
                };
            }
        }
        Sky { atlas, places, stars }
    }
}

impl Map {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn show(&mut self, folder: PathBuf, now: i64) {
        let (send, coming) = channel();
        std::thread::spawn(move || {
            let read = std::panic::catch_unwind(|| atlas::read(&folder));
            // Whoever closes the map does not wait for it.
            drop(send.send(read.unwrap_or(Err("This project cannot be read"))));
        });
        self.open = Some(Open {
            since: now,
            coming: Some(coming),
            sky: None,
            trouble: None,
            turn: (0.0, 0.0, 7.0),
            wanted: (0.5, 0.28, FAR),
            eye: (0.0, 0.0, 0.0),
            at: now,
            clock: 0.0,
            touched_at: now,
            focus: None,
            hover: None,
            words: String::new(),
            drag: None,
            seen: Vec::new(),
            names: Vec::new(),
            size: (0, 0),
            is_stale: true,
        });
    }

    pub fn shut(&mut self) {
        self.open = None;
    }

    pub fn is_moving(&self, now: i64) -> bool {
        self.open.as_ref().is_some_and(|open| open.coming.is_some() || open.is_stale || !self.still && (now - open.touched_at < TURNS_MS || now - open.since < START_MS))
    }

    /// Takes every key while it is open.
    pub fn handle(&mut self, input: &[u8], now: i64) -> Option<Wish> {
        let mut wish = None;
        for part in keys::letters(input) {
            let Some(open) = &mut self.open else { break };
            if keys::is_interrupt(part) {
                self.open = None;
                break;
            }
            if keys::is_escape(part) {
                // One step back, and out in the end.
                if !open.words.is_empty() {
                    open.words.clear();
                } else if open.focus.is_some() {
                    open.look_at(None);
                } else {
                    self.open = None;
                    break;
                }
                open.touch(now);
                continue;
            }
            if let Some(mouse) = keys::mouse(part) {
                open.mouse(mouse, now);
                continue;
            }
            if keys::is_enter(part) {
                open.touch(now);
                if let Some(found) = open.best() {
                    open.look_at(Some(found));
                    open.words.clear();
                } else if open.words.is_empty() {
                    wish = open.question().map(Wish::Ask);
                }
                if wish.is_some() {
                    self.open = None;
                    break;
                }
                continue;
            }
            if keys::is_passive(part) {
                continue;
            }
            open.touch(now);
            match part {
                b"\x7f" | b"\x1b[127u" => drop(open.words.pop()),
                b"\t" => open.next(1),
                b"\x1b[Z" => open.next(-1),
                part if keys::is_arrow(part, b'C') => open.wanted.0 += 0.35,
                part if keys::is_arrow(part, b'D') => open.wanted.0 -= 0.35,
                part if keys::is_arrow(part, b'A') => open.wanted.1 = (open.wanted.1 + 0.18).min(1.3),
                part if keys::is_arrow(part, b'B') => open.wanted.1 = (open.wanted.1 - 0.18).max(-1.3),
                b"+" | b"=" => open.near(0.85),
                b"-" => open.near(1.18),
                part => {
                    if let Some(ch) = std::str::from_utf8(part).ok().and_then(|text| text.chars().next()).filter(|ch| !ch.is_control())
                        && open.words.chars().count() < LONGEST
                    {
                        open.words.push(ch);
                    }
                }
            }
        }
        wish
    }

    /// Draws the words into the canvas, and returns the stars when it is time for a new picture of them. `changed` are the files that
    /// Codex has changed in this turn.
    pub fn paint(&mut self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme, shape: f32, changed: &[String], now: i64) -> Option<Drawing> {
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
                Ok(Ok(atlas)) => (open.sky, open.coming, open.since, open.touched_at) = (Some(Sky::new(atlas)), None, now, now),
                Ok(Err(trouble)) => (open.trouble, open.coming) = (Some(trouble), None),
                Err(TryRecvError::Disconnected) => (open.trouble, open.coming) = (Some("This project cannot be read"), None),
                Err(TryRecvError::Empty) => {}
            }
        }
        let is_new = open.size != size;
        let is_due = is_new || open.is_stale || now - open.at >= FRAME_MS && (now - open.touched_at < TURNS_MS || now - open.since < START_MS);
        let mut drawing = None;
        if is_due {
            let passed = (now - open.at).clamp(0, 120) as f32 / 1000.0;
            (open.at, open.size, open.is_stale) = (now, size, false);
            let haste = if still { 1.0 } else { 1.0 - (-passed * 4.5).exp() };
            if !still {
                open.clock += passed;
                // It turns slowly while you only look.
                if open.drag.is_none() && open.hover.is_none() && open.focus.is_none() {
                    open.wanted.0 += passed * 0.09;
                }
            }
            let near = |old: f32, new: f32| old + (new - old) * haste;
            open.turn = (near(open.turn.0, open.wanted.0), near(open.turn.1, open.wanted.1), near(open.turn.2, open.wanted.2));
            let goal = open.focus.zip(open.sky.as_ref()).map_or((0.0, 0.0, 0.0), |(group, sky)| sky.places[group].0);
            open.eye = (near(open.eye.0, goal.0), near(open.eye.1, goal.1), near(open.eye.2, goal.2));
            drawing = Some(open.draw(size, shape, changed, if still { 1.0 } else { part((now - open.since) as f32, 0.0, START_MS as f32) }));
        }
        open.write(canvas, screen, theme, shape, changed);
        drawing
    }
}

impl Open {
    fn touch(&mut self, now: i64) {
        (self.touched_at, self.is_stale) = (now, true);
    }

    fn near(&mut self, by: f32) {
        self.wanted.2 = (self.wanted.2 * by).clamp(0.75, 6.0);
    }

    fn look_at(&mut self, group: Option<usize>) {
        self.focus = group;
        self.wanted.2 = match group.zip(self.sky.as_ref()) {
            Some((group, sky)) => {
                if sky.atlas.is_small {
                    1.5
                } else {
                    0.85 + sky.places[group].1 * 3.0
                }
            }
            None => FAR,
        };
    }

    fn next(&mut self, by: isize) {
        let Some(count) = self.sky.as_ref().map(|sky| sky.atlas.groups.len() as isize) else { return };
        let at = self.focus.map_or(if by > 0 { -1 } else { count }, |at| at as isize);
        self.look_at(Some((at + by).rem_euclid(count) as usize));
    }

    fn mouse(&mut self, mouse: keys::Mouse, now: i64) {
        let at = (mouse.x, mouse.y);
        if let Some(up) = mouse.wheel() {
            self.touch(now);
            return self.near(if up { 0.88 } else { 1.14 });
        }
        if mouse.is_left_down() {
            self.drag = Some((at, at, false));
        } else if mouse.is_left_up() {
            if let Some((_, _, false)) = self.drag.take() {
                // A click on nothing goes back to the whole project.
                let group = self.under(at);
                self.look_at(group.filter(|group| self.focus != Some(*group)));
            }
        } else if let Some((from, last, has_moved)) = &mut self.drag {
            self.wanted.0 += (at.0 as f32 - last.0 as f32) * 0.022;
            self.wanted.1 = (self.wanted.1 + (at.1 as f32 - last.1 as f32) * 0.045).clamp(-1.3, 1.3);
            *has_moved |= from.0.abs_diff(at.0) > 1 || from.1.abs_diff(at.1) > 0;
            *last = at;
        }
        self.hover = self.under(at);
        self.touch(now);
    }

    /// The group at this place, by its name first.
    fn under(&self, (x, y): (usize, usize)) -> Option<usize> {
        let is_in = |&(left, top, wide, tall): &Area| (left..left + wide).contains(&x) && (top..top + tall).contains(&y);
        let far = |&&(cx, cy, r, _): &&(f32, f32, f32, usize)| ((x as f32 + 0.5 - cx).powi(2) + ((y as f32 + 0.5 - cy) * 2.0).powi(2)).sqrt() / r.max(2.0);
        self.names.iter().find(|(area, _)| is_in(area)).map(|(_, group)| *group).or_else(|| {
            let near = self.seen.iter().filter(|spot| far(spot) < 1.15).min_by(|a, b| far(a).total_cmp(&far(b)));
            near.map(|spot| spot.3)
        })
    }

    fn fits(&self, name: &str) -> bool {
        !self.words.is_empty() && name.to_lowercase().contains(&self.words.to_lowercase())
    }

    /// The group with the best star for what you typed.
    fn best(&self) -> Option<usize> {
        let sky = self.sky.as_ref().filter(|_| !self.words.is_empty())?;
        let words = self.words.to_lowercase();
        let by_name = sky.atlas.groups.iter().position(|group| group.name.to_lowercase().rsplit('/').next() == Some(&words));
        by_name.or_else(|| sky.atlas.nodes.iter().filter(|node| self.fits(&node.name)).max_by_key(|node| node.used).map(|node| node.group))
    }

    /// A good question about what you look at.
    fn question(&self) -> Option<String> {
        let atlas = &self.sky.as_ref()?.atlas;
        let Some(group) = self.focus.map(|group| &atlas.groups[group]) else {
            let mut hubs: Vec<&atlas::Node> = atlas.nodes.iter().filter(|node| node.used > 0 && !node.is_table).collect();
            hubs.sort_by_key(|node| std::cmp::Reverse(node.used));
            let parts: Vec<&str> = atlas.groups.iter().take(6).map(|group| group.name.as_str()).collect();
            let files: Vec<&str> = hubs.iter().take(5).map(|node| node.name.as_str()).collect();
            let start = if files.is_empty() { String::new() } else { format!(". The files most others need are {}", files.join(", ")) };
            return Some(format!("Explain how this project works: what its main parts do ({}), how data flows between them and where to start reading{start}", parts.join(", ")));
        };
        if group.name == DATABASE {
            return Some("Explain the database of this project: what each table is for, how they belong together and who writes to them".into());
        }
        let others: Vec<&str> = group.uses.iter().take(3).map(|(other, _)| atlas.groups[*other].name.as_str()).collect();
        let with = if others.is_empty() { String::new() } else { format!(" and how it works together with {}", others.join(", ")) };
        let files: Vec<&str> = group.nodes.iter().take(4).map(|node| atlas.nodes[*node].name.as_str()).collect();
        Some(format!("Explain what {} does, how it is built{with}. Its main files are {}", group.name, files.join(", ")))
    }

    /// Where a point is on the glass and how far away.
    fn see(&self, (x, y, z): Point, half: f32) -> Option<(f32, f32, f32)> {
        let (x, y, z) = (x - self.eye.0, y - self.eye.1, z - self.eye.2);
        let ((sa, ca), (sb, cb)) = (self.turn.0.sin_cos(), self.turn.1.sin_cos());
        let (x, z) = (x * ca - z * sa, x * sa + z * ca);
        let (y, z) = (y * cb - z * sb, y * sb + z * cb);
        let z = z + self.turn.2;
        // The words on the left need room.
        let aside = WORDS as f32 / self.size.0 as f32 * half;
        (z > 0.12).then_some((x * LENS / z + aside, y * LENS / z, z))
    }

    /// Whether this group belongs to what you look at.
    fn is_part(&self, group: usize) -> bool {
        let Some(sky) = &self.sky else { return true };
        let Some(chosen) = self.hover.or(self.focus) else { return true };
        let linked = |list: &[(usize, u32)]| list.iter().any(|(other, _)| *other == group);
        group == chosen || linked(&sky.atlas.groups[chosen].uses) || linked(&sky.atlas.groups[chosen].used_by)
    }

    fn draw(&mut self, size: (usize, usize), shape: f32, changed: &[String], start: f32) -> Drawing {
        let half = size.0 as f32 / (size.1 as f32 * shape) / 2.0;
        let tau = std::f32::consts::TAU;
        let clock = self.clock;
        let mut on = Drawing::default();
        // Dust far behind everything.
        for i in 0..260u32 {
            let far = 7.0;
            let (sin, cos) = (chance(i + 7000) * tau).sin_cos();
            let y = chance(i + 7100) * 2.0 - 1.0;
            let r = (1.0 - y * y).sqrt();
            if let Some((x, y, _)) = self.see((self.eye.0 + cos * r * far, self.eye.1 + y * far, self.eye.2 + sin * r * far), half) {
                let shine = 0.3 + 0.25 * (clock * (0.4 + chance(i)) + i as f32).sin();
                on.line((x - 0.0008, y), (x + 0.0008, y), shine * start, 0.2 + chance(i) * 0.6, 0.0024);
            }
        }
        let Some(sky) = &self.sky else {
            // It is being read: rings that look around.
            for i in 0..3 {
                let from = clock * (1.4 - i as f32 * 0.5);
                for k in 0..40 {
                    let at = |k: i32| {
                        let (sin, cos) = (from + k as f32 / 40.0 * tau * 0.7).sin_cos();
                        (cos * (0.09 + i as f32 * 0.03), sin * (0.09 + i as f32 * 0.03))
                    };
                    on.line(at(k), at(k + 1), k as f32 / 40.0, 0.7, 0.003);
                }
            }
            return on;
        };
        // Everything starts in one point.
        let big = ease(start);
        let place = |group: usize| {
            let ((x, y, z), r) = sky.places[group];
            ((x * big, y * big, z * big), r * big)
        };
        let star = |node: usize| {
            let ((x, y, z), _) = place(sky.atlas.nodes[node].group);
            let (dx, dy, dz) = sky.stars[node];
            (x + dx * big, y + dy * big, z + dz * big)
        };
        let flash = (-((start - 0.12) / 0.09).powi(2)).exp();
        on.glow((WORDS as f32 / size.0 as f32 * half, 0.0), 0.5, flash * 0.9, 0.9);
        let fog = |z: f32| (1.75 - z * 0.27).clamp(0.2, 1.15);
        let chosen = self.hover.or(self.focus);
        let is_searched = !self.words.is_empty();
        let is_small = sky.atlas.is_small;
        // Light between the groups.
        for (from, group) in sky.atlas.groups.iter().enumerate() {
            for &(to, threads) in &group.uses {
                let is_near = chosen.is_none_or(|chosen| chosen == from || chosen == to);
                let much = if !is_near || is_searched {
                    0.1
                } else if chosen.is_some() {
                    1.0
                } else if is_small {
                    0.42
                } else {
                    0.7
                };
                let strong = (0.36 + 0.15 * (threads as f32).ln()).min(1.0) * much;
                let (a, b) = (place(from).0, place(to).0);
                // They bend a little, so there and back are two ways.
                let lift = 0.16 + 0.1 * chance((from * 31 + to) as u32);
                let middle = ((a.0 + b.0) / 2.0 + (b.2 - a.2) * lift, (a.1 + b.1) / 2.0 - lift * 0.6, (a.2 + b.2) / 2.0 - (b.0 - a.0) * lift);
                let at = |t: f32| {
                    let (u, v, w) = ((1.0 - t).powi(2), 2.0 * t * (1.0 - t), t * t);
                    (a.0 * u + middle.0 * v + b.0 * w, a.1 * u + middle.1 * v + b.1 * w, a.2 * u + middle.2 * v + b.2 * w)
                };
                let mut last = None;
                for i in 0..=18 {
                    let here = self.see(at(i as f32 / 18.0), half);
                    if let (Some((x, y, z)), Some((lx, ly))) = (here, last) {
                        // Brighter where it arrives.
                        on.line((lx, ly), (x, y), strong * fog(z) * (0.45 + i as f32 / 18.0 * 0.75), if chosen == Some(to) { 0.95 } else { 0.35 }, 0.0014);
                    }
                    last = here.map(|(x, y, _)| (x, y));
                }
                if much > 0.2 {
                    for k in 0..(1 + (threads as f32).log10() as usize).min(3) {
                        let t = (clock * 0.22 + chance((from * 7 + to * 13 + k * 5) as u32)).fract();
                        if let Some((x, y, z)) = self.see(at(t), half) {
                            on.glow((x, y), 0.02 / z.max(0.6), 1.1 * much.max(0.6) * fog(z) * big, 1.0);
                        }
                    }
                }
            }
        }
        let is_changed = |name: &str| changed.iter().any(|file| file == name || name.ends_with(&format!("/{file}")) || file.ends_with(&format!("/{name}")));
        self.seen.clear();
        for (i, group) in sky.atlas.groups.iter().enumerate() {
            let (at, r) = place(i);
            let Some((x, y, z)) = self.see(at, half) else { continue };
            let round = r * LENS / z;
            self.seen.push(((x / half + 1.0) / 2.0 * size.0 as f32, (y + 0.5) * size.1 as f32, round / half / 2.0 * size.0 as f32, i));
            let much = if chosen.is_some() && !self.is_part(i) { 0.25 } else { 1.0 };
            let hue = if group.name == DATABASE { 1.7 } else { 0.1 + chance(i as u32 + 40) * 0.75 };
            on.glow((x, y), (round * 1.9).min(0.6), 0.34 * much * much * (z / 1.6).min(1.0) * fog(z) * big, hue);
            let is_chosen = chosen == Some(i);
            for k in 0..3 {
                let from = clock * (0.25 + chance((i * 3 + k) as u32) * 0.3) * if k == 1 { -1.0 } else { 1.0 } + k as f32 * 2.1;
                let r = round * (1.12 + k as f32 * 0.06);
                let long = if is_chosen { 1.9 } else { 0.9 };
                let count = 14;
                for j in 0..count {
                    let at = |j: i32| {
                        let (sin, cos) = (from + j as f32 / count as f32 * long).sin_cos();
                        (x + cos * r, y + sin * r)
                    };
                    on.line(
                        at(j),
                        at(j + 1),
                        (if is_chosen {
                            1.15
                        } else if is_small {
                            0.3
                        } else {
                            0.62
                        }) * much
                            * fog(z)
                            * big,
                        hue,
                        if is_chosen { 0.0026 } else { 0.0014 },
                    );
                }
            }
            for (rank, &node) in group.nodes.iter().take(MOST_DRAWN).enumerate() {
                let Some((x, y, z)) = self.see(star(node), half) else { continue };
                let about = &sky.atlas.nodes[node];
                let weight = (1.0 + about.used as f32).ln();
                let is_found = self.fits(&about.name);
                let much = if is_searched { if is_found { 1.5 } else { 0.15 } } else { much };
                let light = (0.9 + weight * 0.16).min(1.4) * much * fog(z) * big;
                let wide = ((0.0085 + weight * 0.0036) / z.max(0.5)).clamp(0.0024, 0.02);
                if about.is_table {
                    // A small disk.
                    let r = 0.03 / z;
                    for k in 0..12 {
                        let at = |k: i32| {
                            let (sin, cos) = (k as f32 / 12.0 * tau).sin_cos();
                            (x + cos * r, y + sin * r * 0.45)
                        };
                        on.line(at(k), at(k + 1), light, hue, 0.0018);
                    }
                } else {
                    on.line((x - wide * 0.2, y), (x + wide * 0.2, y), light, hue + 0.12, wide);
                }
                if rank < 4 && weight > 1.0 || is_found || is_small {
                    on.glow((x, y), wide * 5.0, 0.85 * much.min(1.2) * fog(z) * big, hue + 0.15);
                }
                if is_changed(&about.name) {
                    let beat = (clock * 0.9).fract();
                    on.glow((x, y), 0.05 / z.max(0.7), 1.0, 1.9);
                    on.circle((x, y), 0.02 / z + beat * 0.05, 1.0 - beat, 1.9, 0.0026);
                }
            }
        }
        // Inside a group every thread of its own files can be seen.
        if let Some(focus) = self.focus {
            let mut count = 0;
            for &(from, to) in &sky.atlas.links {
                let (a, b) = (sky.atlas.nodes[from].group, sky.atlas.nodes[to].group);
                if a != focus && b != focus || count > 900 {
                    continue;
                }
                count += 1;
                if let (Some(p), Some(q)) = (self.see(star(from), half), self.see(star(to), half)) {
                    on.line((p.0, p.1), (q.0, q.1), if a == b { 0.3 } else { 0.16 }, 0.55, 0.0011);
                }
            }
        }
        on
    }

    fn write(&mut self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme, shape: f32, changed: &[String]) {
        let (cols, rows) = self.size;
        let half = cols as f32 / (rows as f32 * shape) / 2.0;
        let palette = &theme.palette;
        let plain = Cell::default();
        let (quiet, strong, key) = (plain.fg(palette.soft), plain.at(BOLD), plain.fg(palette.menu));
        let mut put = |x: usize, y: usize, text: &str, style: Cell, room: usize| -> usize {
            if y >= rows || x >= cols {
                return 0;
            }
            let cells: Vec<Cell> = screen.cells(text).into_iter().map(|cell| Cell { fg: style.fg, at: style.at, bg: style.bg, ..cell }).collect();
            let cells = cut(&cells, room.min(cols - x), quiet);
            canvas.cells[y * cols + x..y * cols + x + cells.len()].copy_from_slice(&cells);
            cells.len()
        };
        self.names.clear();
        let Some(sky) = &self.sky else {
            let text = self.trouble.unwrap_or("Reading your project");
            let x = ((WORDS + cols).saturating_sub(text.chars().count())) / 2;
            put(x, rows / 2 + rows / 5, text, strong, cols);
            put(LEFT, rows - 2, "Esc back", quiet, WORDS);
            return;
        };
        let atlas = &sky.atlas;
        // The names of the groups, the nearest first. One that has no room is left out.
        let mut spots: Vec<(f32, f32, f32, f32, usize)> = atlas
            .groups
            .iter()
            .enumerate()
            .filter_map(|(i, _)| {
                let (at, r) = sky.places[i];
                let (x, y, z) = self.see(at, half)?;
                Some((z, (x / half + 1.0) / 2.0 * cols as f32, (y + 0.5) * rows as f32, r * LENS / z * rows as f32, i))
            })
            .collect();
        let chosen = self.hover.or(self.focus);
        spots.sort_by(|a, b| (chosen != Some(a.4)).cmp(&(chosen != Some(b.4))).then(a.0.total_cmp(&b.0)));
        let mut taken: Vec<Area> = vec![(0, 0, WORDS + LEFT + 1, rows), (0, rows - 2, cols, 2)];
        let is_free = |taken: &[Area], (left, top, wide, tall): Area| {
            left + wide < cols && top + tall < rows && taken.iter().all(|&(x, y, w, h)| left > x + w || x > left + wide || top >= y + h || y >= top + tall)
        };
        for (z, x, y, r, i) in spots {
            let group = &atlas.groups[i];
            let name = if atlas.is_small { named(&group.name) } else { short(&group.name) };
            let count = if self.words.is_empty() {
                if atlas.is_small && chosen != Some(i) && group.name != DATABASE { String::new() } else { size_of(atlas, i) }
            } else {
                match group.nodes.iter().filter(|&&node| self.fits(&atlas.nodes[node].name)).count() {
                    0 => continue,
                    found => format!("{found} found"),
                }
            };
            let wide = name.chars().count().max(count.chars().count());
            let (left, top) = (x - wide as f32 / 2.0, y + r.min(rows as f32 * 0.4) + 1.0);
            if left < 0.0 || top < 0.0 {
                continue;
            }
            let area = (left as usize, top as usize, wide, if count.is_empty() { 1 } else { 2 });
            if !is_free(&taken, area) {
                continue;
            }
            taken.push(area);
            let is_chosen = chosen == Some(i);
            let style = if is_chosen {
                key.at(BOLD)
            } else if z < 3.4 && self.is_part(i) {
                strong
            } else {
                quiet
            };
            put(area.0 + (wide - name.chars().count()) / 2, area.1, &name, style, wide);
            put(area.0 + (wide - count.chars().count()) / 2, area.1 + 1, &count, quiet, wide);
            self.names.push((area, i));
        }
        // Names of files: those of the group you are in, or of the whole project when it is small.
        let files: Vec<usize> = match self.focus {
            _ if atlas.is_small => Vec::new(),
            Some(focus) => atlas.groups[focus].nodes.iter().copied().take(14).collect(),
            None if !self.words.is_empty() => {
                let mut all: Vec<usize> = (0..atlas.nodes.len()).filter(|&node| self.words.is_empty() || self.fits(&atlas.nodes[node].name)).collect();
                all.sort_by_key(|&node| std::cmp::Reverse(atlas.nodes[node].used));
                all.truncate(12);
                all
            }
            None => Vec::new(),
        };
        for node in files {
            let about = &atlas.nodes[node];
            let ((x, y, z), (dx, dy, dz)) = (sky.places[about.group].0, sky.stars[node]);
            let Some((x, y, _)) = self.see((x + dx, y + dy, z + dz), half) else { continue };
            let name = &named(&about.name);
            let (x, y) = ((x / half + 1.0) / 2.0 * cols as f32 + 2.0, (y + 0.5) * rows as f32);
            if x < 0.0 || y < 0.0 {
                continue;
            }
            let area = (x as usize, y as usize, name.chars().count(), 1);
            if is_free(&taken, area) {
                taken.push(area);
                put(area.0, area.1, name, if self.words.is_empty() { plain.fg(palette.menu) } else { key.at(BOLD) }, area.2);
            }
        }

        // The words on the left.
        let wide = WORDS - 2;
        let mut y = 1;
        let number = |count: usize| match count {
            0..=9_999 => count.to_string(),
            _ => format!("{}k", count / 1000),
        };
        let title = |put: &mut dyn FnMut(usize, usize, &str, Cell, usize) -> usize, y: &mut usize, text: &str| {
            let size = put(LEFT, *y, text, quiet, wide);
            put(LEFT + size + 1, *y, &"─".repeat(wide.saturating_sub(size + 1)), plain.fg(palette.rule), wide.saturating_sub(size + 1));
            *y += 1;
        };
        let last = rows.saturating_sub(4);
        match self.focus.or(self.hover) {
            None => {
                put(LEFT, y, &atlas.name, strong, wide);
                let tables = if atlas.tables > 0 { format!(" · {} tables", atlas.tables) } else { String::new() };
                put(LEFT, y + 1, &format!("{} files · {} lines{tables}", number(atlas.files), number(atlas.lines)), quiet, wide);
                y += 3;
                title(&mut put, &mut y, "LANGUAGES");
                for (name, lines) in atlas.languages.iter().take(last.saturating_sub(y).min(5)) {
                    let percent = lines * 100 / atlas.lines.max(1);
                    put(LEFT, y, name, plain, 12);
                    let full = (percent * 14).div_ceil(100);
                    for i in 0..14 {
                        put(LEFT + 13 + i, y, if i < full { "━" } else { "─" }, plain.fg(if i < full { theme.glow(i as f64 / 28.0) } else { palette.rule }), 1);
                    }
                    put(LEFT + 29, y, &format!("{:>3}%", percent.max(1)), quiet, 5);
                    y += 1;
                }
                y += 1;
                let mut hubs: Vec<&atlas::Node> = atlas.nodes.iter().filter(|node| node.used > 0 && !node.is_table).collect();
                hubs.sort_by_key(|node| std::cmp::Reverse(node.used));
                if !hubs.is_empty() && y + 2 < last {
                    title(&mut put, &mut y, "EVERYBODY NEEDS");
                    for node in hubs.iter().take(last.saturating_sub(y).min(7)) {
                        self::line(&mut put, y, &node.name, node.used, plain, quiet, wide);
                        y += 1;
                    }
                }
            }
            Some(at) => {
                let group = &atlas.groups[at];
                put(LEFT, y, &group.name, key.at(BOLD), wide);
                put(LEFT, y + 1, &size_of(atlas, at), quiet, wide);
                y += 3;
                for (name, list) in [("NEEDS", &group.uses), ("IS NEEDED BY", &group.used_by)] {
                    if list.is_empty() || y + 2 >= last {
                        continue;
                    }
                    title(&mut put, &mut y, name);
                    for &(other, threads) in list.iter().take(last.saturating_sub(y).min(5)) {
                        self::line(&mut put, y, &atlas.groups[other].name, if atlas.is_small { 0 } else { threads }, plain, quiet, wide);
                        y += 1;
                    }
                    y += 1;
                }
                if y + 2 < last && (!atlas.is_small || group.name == DATABASE) {
                    title(&mut put, &mut y, if group.name == DATABASE { "TABLES" } else { "MAIN FILES" });
                    for &node in group.nodes.iter().take(last - y).take(8) {
                        let node = &atlas.nodes[node];
                        self::line(&mut put, y, &node.name, node.used, plain, quiet, wide);
                        y += 1;
                    }
                }
            }
        }
        let changes = changed.len();
        if changes > 0 {
            put(LEFT, rows - 4, &format!("● {changes} changed by Codex right now"), plain.fg(Color::rgb(if theme.light { 0xc25a00 } else { 0xff9d3c })), wide);
        }
        let mut x = LEFT;
        if self.words.is_empty() {
            let ask = if self.focus.is_some() { "ask Codex about it" } else { "ask Codex to explain it" };
            for (name, about) in [
                ("drag", "turn"),
                ("wheel", "closer"),
                ("click", "go inside"),
                ("type", "find a file"),
                ("Enter", ask),
                ("Esc", if self.focus.is_some() { "back" } else { "close" }),
            ] {
                if x + name.len() + about.len() + 4 > cols {
                    break;
                }
                x += put(x, rows - 2, name, key, 20) + 1;
                x += put(x, rows - 2, about, quiet, 30) + 3;
            }
        } else {
            x += put(x, rows - 2, "❯ ", key.at(BOLD), 2);
            x += put(x, rows - 2, &self.words.clone(), strong, LONGEST + 2);
            x += put(x, rows - 2, "▏", key, 1) + 2;
            put(x, rows - 2, if self.best().is_some() { "Enter goes there · Esc clears" } else { "Nothing has that name" }, quiet, 40);
        }
    }
}

/// A name and its number at the right edge. Of a long path the end counts.
fn line(put: &mut dyn FnMut(usize, usize, &str, Cell, usize) -> usize, y: usize, name: &str, count: u32, style: Cell, quiet: Cell, wide: usize) {
    let count = if count == 0 { String::new() } else { count.to_string() };
    let room = wide - count.len() - 1;
    let long = name.chars().count();
    let name = if long > room { format!("…{}", name.chars().skip(long + 1 - room).collect::<String>()) } else { name.into() };
    put(LEFT, y, &name, style, room);
    put(LEFT + wide - count.len(), y, &count, quiet, count.len());
}

/// What stands below a name.
fn size_of(atlas: &Atlas, at: usize) -> String {
    let group = &atlas.groups[at];
    let count = group.nodes.len();
    let word = |one: &'static str, many: &'static str| if count == 1 { one } else { many };
    match () {
        _ if group.name == DATABASE => format!("{count} {}", word("table", "tables")),
        _ if atlas.is_small => match atlas.nodes[group.nodes[0]].used {
            0 => "nobody needs it".into(),
            1 => "1 file needs it".into(),
            used => format!("{used} files need it"),
        },
        _ => format!("{count} {}", word("file", "files")),
    }
}

/// The name of a file. One like `index.ts` says nothing without its folder.
fn named(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    let last = parts[parts.len() - 1];
    let is_common = ["index.", "mod.", "main.", "page.", "layout.", "route.", "handler.", "steps.", "__init__."].iter().any(|start| last.starts_with(start));
    if is_common && parts.len() > 1 { parts[parts.len() - 2..].join("/") } else { last.into() }
}

/// The last two folders of a path.
fn short(name: &str) -> String {
    let parts: Vec<&str> = name.split('/').collect();
    let from = parts.len().saturating_sub(2);
    parts[from..].join("/").chars().take(28).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(folder: &str) -> Map {
        let mut map = Map::default();
        map.show(folder.into(), 1_000);
        let (mut canvas, mut screen) = (Grid::new(160, 44), Screen::new(160, 44));
        for i in 0..400 {
            map.paint(&mut canvas, &mut screen, &Theme::named(""), 2.0, &[], 1_000 + i);
            if map.open.as_ref().unwrap().coming.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        map
    }

    fn words(map: &mut Map, now: i64) -> String {
        let (mut canvas, mut screen) = (Grid::new(160, 44), Screen::new(160, 44));
        map.paint(&mut canvas, &mut screen, &Theme::named(""), 2.0, &["src/map.rs".into()], now);
        (0..44).map(|y| screen.text(canvas.row(y)) + "\n").collect()
    }

    #[test]
    fn shows_this_very_project() {
        let mut map = map(env!("CARGO_MANIFEST_DIR"));
        for i in 0..60 {
            words(&mut map, 2_000 + i * 80);
        }
        let text = words(&mut map, 9_000);
        for wanted in ["LANGUAGES", "Rust", "EVERYBODY NEEDS", "src", "1 changed by Codex", "ask Codex"] {
            assert!(text.contains(wanted), "{wanted}\n{text}");
        }
        // Inside a group, one step back, and out.
        assert_eq!(map.handle(b"\t", 9_100), None);
        assert!(words(&mut map, 9_300).contains("Esc back"));
        map.handle(b"\x1b", 9_400);
        assert!(words(&mut map, 9_500).contains("LANGUAGES") && map.is_open());
        map.handle(b"grid", 9_600);
        assert!(words(&mut map, 9_700).contains("Enter goes there"));
        assert_eq!(map.handle(b"\r", 9_800), None);
        assert_eq!(map.open.as_ref().unwrap().focus, map.open.as_ref().unwrap().sky.as_ref().unwrap().atlas.groups.iter().position(|group| group.name == "src/grid.rs"));
        // Enter asks, and it is you who sends it.
        let Some(Wish::Ask(question)) = map.handle(b"\r", 9_900) else { panic!() };
        assert!(question.starts_with("Explain what src/grid.rs does") && !question.contains('\n') && !map.is_open());
    }

    #[test]
    fn mouse_turns_and_chooses() {
        let mut map = map(env!("CARGO_MANIFEST_DIR"));
        for i in 0..60 {
            words(&mut map, 2_000 + i * 80);
        }
        let (area, group) = map.open.as_ref().unwrap().names[0];
        let at = format!("{};{}", area.0 + 1, area.1 + 1);
        map.handle(format!("\x1b[<0;{at}M\x1b[<0;{at}m").as_bytes(), 8_000);
        assert_eq!(map.open.as_ref().unwrap().focus, Some(group));
        let before = map.open.as_ref().unwrap().wanted;
        // Dragging turns it and chooses nothing.
        map.handle(b"\x1b[<0;100;20M\x1b[<32;120;24M\x1b[<0;120;24m\x1b[<64;100;20M", 8_100);
        let open = map.open.as_ref().unwrap();
        assert!(open.wanted.0 > before.0 && open.wanted.1 > before.1 && open.wanted.2 < before.2 && open.focus == Some(group));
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
                map.paint(&mut canvas, &mut screen, &theme, 2.0, &[], 10_000 + (i * 20 + k) as i64 * 100);
                assert!(map.is_open());
            }
        }
        let (mut canvas, mut screen) = (Grid::new(69, 20), Screen::new(69, 20));
        map.paint(&mut canvas, &mut screen, &theme, 2.0, &[], 90_000);
        assert!(!map.is_open());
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
