//! The suit: the whole window becomes a room with depth, seen through a visor. It is made of lines in space, so the same room can be a picture
//! or, where a terminal shows none, a drawing made of dots. The text stands in front of it.

use crate::color::{Color, Theme};
use crate::sprite::file;

/// Column, row, columns and rows.
pub type Area = (usize, usize, usize, usize);

/// How wide you see. Small values pull the walls closer.
const LENS: f32 = 0.62;
const NEAR: f32 = 0.22;
const FAR: f32 = 15.0;
/// Pixels of a cell in a picture, and dots of a cell without one. Whole numbers, so every part ends where a cell ends.
pub const FINE: (usize, usize) = (5, 10);
pub const DOTS: (usize, usize) = (2, 4);
const HUES: usize = 9;

const CASTLE: usize = 3;
const GRAIN: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
const LIGHTS: usize = 28;

pub struct Place {
    pub name: &'static str,
    pub about: &'static str,
}

pub const PLACES: [Place; 4] = [
    Place { name: "workshop", about: "a room of light around you" },
    Place { name: "orbit", about: "high above a sleeping planet" },
    Place { name: "hyperspace", about: "faster than everything" },
    Place { name: "castle", about: "candles, stars and old magic" },
];

/// A ring of light: where it starts, how old it is from 0 to 1 and what it tells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    pub at: (f32, f32),
    pub age: f32,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Touch,
    Sent,
    Done,
}

/// Everything one picture depends on.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub place: usize,
    /// Columns and rows, and how much taller than wide a cell is.
    pub size: (usize, usize),
    pub shape: f32,
    /// How far you have flown, and seconds.
    pub way: f32,
    pub clock: f32,
    pub speed: f32,
    /// How much of the suit has started, from 0 to 1.
    pub start: f32,
    /// Where everything meets, in parts of the window, and where you look, from -1 to 1.
    pub middle: (f32, f32),
    pub look: (f32, f32),
    /// Your hand, in parts of the window, and how clear it is. Then where it has been, and how long ago in seconds.
    pub hand: (f32, f32, f32),
    pub trail: Vec<(f32, f32, f32)>,
    pub alarm: f32,
    pub waves: Vec<Wave>,
    /// How full the context and how much of the limit is used.
    pub gauges: [Option<f32>; 2],
}

/// A line on the glass, in heights of the window from its middle.
pub struct Line {
    from: (f32, f32),
    to: (f32, f32),
    light: f32,
    hue: f32,
    wide: f32,
}

/// A soft spot of light.
pub struct Glow {
    at: (f32, f32),
    size: f32,
    light: f32,
    hue: f32,
}

pub type Point = (f32, f32, f32);

#[derive(Default)]
pub struct Drawing {
    pub lines: Vec<Line>,
    pub glows: Vec<Glow>,
}

impl Drawing {
    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), light: f32, hue: f32, wide: f32) {
        if light > 0.012 {
            self.lines.push(Line { from, to, light, hue, wide });
        }
    }

    pub fn glow(&mut self, at: (f32, f32), size: f32, light: f32, hue: f32) {
        if light > 0.012 && size > 0.001 {
            self.glows.push(Glow { at, size, light, hue });
        }
    }

    pub fn circle(&mut self, at: (f32, f32), r: f32, light: f32, hue: f32, wide: f32) {
        self.lines.extend(circle(at, r, light, hue, wide));
    }
}

pub fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

pub fn part(at: f32, from: f32, to: f32) -> f32 {
    ((at - from) / (to - from)).clamp(0.0, 1.0)
}

/// The same every time, and different for every number.
pub fn chance(seed: u32) -> f32 {
    let mut n = seed.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    n = (n ^ (n >> 15)).wrapping_mul(0x85eb_ca6b);
    n = (n ^ (n >> 13)).wrapping_mul(0xc2b2_ae35);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
}

struct Pencil<'a> {
    view: &'a View,
    half: f32,
    on: Drawing,
}

impl Pencil<'_> {
    /// Where a point in space is on the glass. You stand at zero and look along z. What is near moves more when you move.
    fn see(&self, (x, y, z): Point) -> (f32, f32) {
        let (lx, ly) = self.view.look;
        let (mx, my) = ((self.view.middle.0 - 0.5) * 2.0 * self.half, self.view.middle.1 - 0.5);
        // The middle moves only far away, so what is next to you still fills the whole window.
        let deep = part(z, 0.4, 3.0);
        (LENS * (x - lx * 0.42) / z - lx * 0.03 + mx * deep, LENS * (y - ly * 0.26) / z - ly * 0.02 + my * deep)
    }

    fn fog(z: f32) -> f32 {
        (-z / 5.5).exp() * part(z, NEAR, 0.7)
    }

    fn flat(&mut self, from: (f32, f32), to: (f32, f32), light: f32, hue: f32, wide: f32) {
        self.on.line(from, to, light, hue, wide);
    }

    fn glow(&mut self, at: (f32, f32), size: f32, light: f32, hue: f32) {
        self.on.glow(at, size, light, hue);
    }

    /// A line in space. Its far end is darker and thinner.
    fn space(&mut self, mut a: Point, mut b: Point, light: f32, hue: f32) {
        if a.2 > b.2 {
            std::mem::swap(&mut a, &mut b);
        }
        if b.2 <= NEAR || a.2 >= FAR {
            return;
        }
        let along = |a: Point, b: Point, t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
        if a.2 < NEAR {
            a = along(a, b, (NEAR - a.2) / (b.2 - a.2));
        }
        // Long ones are cut, so the light can fade along the way. Near you they need more pieces.
        let pieces = if b.2 - a.2 > 0.05 { ((b.2 / a.2).ln() * 5.0).ceil().clamp(1.0, 24.0) as usize } else { 1 };
        let mut last = a;
        for i in 1..=pieces {
            let z = a.2 * (b.2 / a.2).powf(i as f32 / pieces as f32);
            let next = if pieces == 1 { b } else { along(a, b, (z - a.2) / (b.2 - a.2)) };
            let middle = (last.2 + next.2) / 2.0;
            let (from, to) = (self.see(last), self.see(next));
            self.flat(from, to, light * Self::fog(middle) * self.comes(middle), hue, (0.0028 / middle).clamp(0.0011, 0.0055));
            last = next;
        }
    }

    /// At the start the room builds itself from far away towards you, and a wave of light runs through it when Codex is done.
    fn comes(&self, z: f32) -> f32 {
        let t = part(self.view.start, 0.12, 0.72);
        let front = FAR * (1.0 - ease(t)).powf(1.3);
        let there = part(z, front * 0.92 - 0.2, front + 0.3);
        let edge = if t < 1.0 { (-((z - front) / 0.7).powi(2)).exp() * 2.2 } else { 0.0 };
        let wave = |wave: &Wave| match wave.kind {
            Kind::Done => (-((z - wave.age * 13.0) / 0.9).powi(2)).exp() * 2.4 * (1.0 - wave.age),
            Kind::Sent => (-((z - ease(wave.age) * 14.0) / 0.6).powi(2)).exp() * 1.6 * (1.0 - wave.age),
            Kind::Touch => 0.0,
        };
        there + edge + self.view.waves.iter().map(wave).sum::<f32>()
    }

    /// Part of a circle on the glass.
    #[allow(clippy::too_many_arguments)]
    fn arc(&mut self, (x, y): (f32, f32), r: f32, from: f32, to: f32, light: f32, hue: f32, wide: f32) {
        let count = ((to - from).abs() * (r * 60.0).sqrt() * 5.0).ceil().clamp(3.0, 90.0) as usize;
        let at = |i: usize| {
            let angle = from + (to - from) * i as f32 / count as f32;
            (x + angle.cos() * r, y + angle.sin() * r)
        };
        for i in 0..count {
            self.flat(at(i), at(i + 1), light, hue, wide);
        }
    }

    fn workshop(&mut self) {
        let (w, h, cut) = (self.half * 1.75, 0.86, 0.3);
        let step = 1.2;
        let off = self.view.way.rem_euclid(step);
        let first = (self.view.way / step).floor() as i64;
        for k in 0..13 {
            let z = k as f32 * step - off;
            let strong = (first + k).rem_euclid(4) == 0;
            let (light, hue) = if strong { (1.7, 0.9) } else { (0.9, 0.3) };
            let corners = [(-w + cut, -h), (w - cut, -h), (w, -h + cut), (w, h - cut), (w - cut, h), (-w + cut, h), (-w, h - cut), (-w, -h + cut)];
            for i in 0..8 {
                let (a, b) = (corners[i], corners[(i + 1) % 8]);
                self.space((a.0, a.1, z), (b.0, b.1, z), light, hue);
            }
            if strong {
                // A second frame a little inside, and lamps at its corners.
                let inner = 0.93;
                for i in [1, 3, 5, 7] {
                    let (a, b) = (corners[i], corners[(i + 1) % 8]);
                    self.space((a.0 * inner, a.1 * inner, z), (b.0 * inner, b.1 * inner, z), 1.5, 1.0);
                }
            }
            // The floor has a finer grid.
            for half in [0.25, 0.5, 0.75] {
                self.space((-w + cut, h, z + step * half), (w - cut, h, z + step * half), 0.62, 0.1);
            }
            // Glass panes hang on the walls and carry a drawing of their own.
            let number = first + k;
            if number.rem_euclid(2) == 0 {
                let side = if number.rem_euclid(4) == 0 { -1.0 } else { 1.0 };
                let x = side * (w - 0.16);
                let (top, low, from, to) = (-0.46, 0.2, z + 0.12, z + step - 0.12);
                for (a, b) in [((top, from), (top, to)), ((low, from), (low, to)), ((top, from), (low, from)), ((top, to), (low, to))] {
                    self.space((x, a.0, a.1), (x, b.0, b.1), 0.95, 0.6);
                }
                let mut last = None;
                for i in 0..=12 {
                    let at = i as f32 / 12.0;
                    let up = 0.5 + 0.42 * ((at * 9.0 + number as f32 * 1.7 + self.view.clock * 0.6).sin() * 0.6 + (at * 17.0 + number as f32).sin() * 0.4);
                    let point = (x, low - 0.06 - (low - top - 0.14) * up, from + 0.05 + (to - from - 0.1) * at);
                    if let Some(last) = last {
                        self.space(last, point, 1.3, 0.95);
                    }
                    last = Some(point);
                }
            }
        }
        for i in 0..=12 {
            let x = (-1.0 + i as f32 / 6.0) * (w - cut);
            self.space((x, h, NEAR), (x, h, FAR), if i % 6 == 0 { 1.2 } else { 0.8 }, 0.15);
        }
        for i in 0..=4 {
            let x = (-1.0 + i as f32 / 2.0) * (w - cut);
            self.space((x, -h, NEAR), (x, -h, FAR), 0.7, 0.3);
        }
        // Lamps in the ceiling, and dust in their light.
        for k in 0..13 {
            let z = k as f32 * step - off;
            for x in [-0.42, 0.42] {
                self.space((x * w, -h + 0.02, z + 0.3), (x * w, -h + 0.02, z + 0.8), 2.4, 0.95);
                let deep = z + 0.55;
                if deep > 0.4 {
                    let at = self.see((x * w, -h + 0.02, deep));
                    self.glow(at, (0.16 / deep).min(0.2), 0.5 * Self::fog(deep) * self.comes(deep).min(1.5), 0.7);
                    // The floor shines a little below them.
                    let at = self.see((x * w, h, deep));
                    self.glow(at, (0.2 / deep).min(0.24), 0.24 * Self::fog(deep) * self.comes(deep).min(1.5), 0.4);
                }
            }
            for side in [-1.0, 1.0] {
                self.space((side * w, 0.32, z), (side * w, 0.32, z + step), 0.8, 0.5);
                self.space((side * w, 0.32, z + 0.6), (side * w, h - cut, z + 0.6), 0.5, 0.3);
            }
        }
        self.dust(90, 0.8);
        for (x, y) in [(-w, -h + cut), (w, -h + cut), (-w, h - cut), (w, h - cut)] {
            self.space((x, y, NEAR), (x, y, FAR), 1.0, 0.3);
        }
        self.gate(0.05);
        self.gate(0.17);
    }

    /// Rings around the point where everything meets.
    fn gate(&mut self, r: f32) {
        let center = self.see((0.0, 0.0, 16.0));
        let on = part(self.view.start, 0.05, 0.4);
        self.glow(center, r * 2.6, 0.2 * on, 0.5);
        let clock = self.view.clock;
        let tau = std::f32::consts::TAU;
        for (i, (size, speed, long)) in [(1.0, 0.25, 0.8), (1.5, -0.18, 0.55), (2.15, 0.1, 0.9)].into_iter().enumerate() {
            for third in 0..3 {
                let from = clock * speed + third as f32 * tau / 3.0;
                self.arc(center, r * size, from, from + tau / 3.0 * long * ease(on), (0.75 - i as f32 * 0.16) * on, 0.7, 0.0016);
            }
        }
    }

    /// Specks that float at every depth.
    fn dust(&mut self, count: u32, hue: f32) {
        for i in 0..count {
            let deep = 8.0;
            let z = NEAR + (chance(i + 2000) * deep - self.view.way).rem_euclid(deep);
            let drift = (self.view.clock * (0.1 + chance(i) * 0.2) + i as f32).sin() * 0.06;
            let (x, y) = self.see(((chance(i + 2100) - 0.5) * 3.4 * self.half, (chance(i + 2200) - 0.5) * 1.6 + drift, z));
            let light = part(z, NEAR, 0.8) * (1.0 - z / deep) * (0.4 + chance(i + 5) * 0.7) * self.comes(z).min(1.5);
            self.flat((x - 0.0008, y), (x + 0.0008, y), light, hue, (0.004 / z).clamp(0.0015, 0.006));
        }
    }

    fn orbit(&mut self) {
        let tau = std::f32::consts::TAU;
        // Stars, each at its own depth. The faster you are the longer they get.
        for i in 0..420u32 {
            let deep = 13.0;
            let z = NEAR + (chance(i * 3) * deep - self.view.way * 0.8).rem_euclid(deep);
            let (x, y) = ((chance(i * 3 + 1) - 0.5) * 11.0 * self.half, (chance(i * 3 + 2) - 0.62) * 8.0);
            let long = 0.012 * z + self.view.speed * 0.22;
            let shine = 0.7 + 0.3 * (self.view.clock * (0.8 + chance(i) * 2.0) + i as f32).sin();
            let (from, to) = (self.see((x, y, z)), self.see((x, y, z + long)));
            let light = (1.5 - z / deep * 1.1) * shine * part(z, NEAR, 1.2) * (0.4 + chance(i + 7) * 0.6) * self.comes(z).min(1.6);
            self.flat(from, to, light.min(1.4), if i % 5 == 0 { 0.1 } else { 0.95 }, (0.0045 / z).clamp(0.0012, 0.0036));
        }
        // The planet fills the lower edge. Its far side is hidden.
        let (cy, cz, r) = (5.64, 1.25, 5.44);
        let spin = self.view.clock * 0.02 + self.view.way * 0.03;
        let tilt = 0.38f32;
        let on = part(self.view.start, 0.15, 0.75);
        let point = |lat: f32, long: f32| {
            let (x, y, z) = (lat.cos() * long.cos(), lat.sin(), lat.cos() * long.sin());
            (x * r, cy + (y * tilt.cos() - z * tilt.sin()) * r, cz + (y * tilt.sin() + z * tilt.cos()) * r)
        };
        let faces = |p: Point| (p.0 * p.0 + (p.1 - cy) * p.1 + (p.2 - cz) * p.2) < -0.02;
        let mut mesh = |points: &mut dyn Iterator<Item = Point>, light: f32, hue: f32| {
            let mut last: Option<Point> = None;
            for point in points {
                if let Some(last) = last
                    && faces(last)
                    && faces(point)
                    && last.2 > NEAR
                    && point.2 > NEAR
                {
                    let (from, to) = (self.see(last), self.see(point));
                    if from.1 < 0.56 || to.1 < 0.56 {
                        // Towards the edge it shines through more air.
                        let rim = 1.0 - ((last.0 * last.0 + (last.1 - cy) * last.1 + (last.2 - cz) * last.2) / (r * -1.9)).clamp(0.0, 1.0);
                        self.flat(from, to, light * (0.3 + rim * 0.75) * on, hue + rim * 0.5, 0.0015);
                    }
                }
                last = Some(point);
            }
        };
        for i in 0..72 {
            let long = i as f32 / 72.0 * tau + spin;
            mesh(&mut (0..=120).map(|j| point((j as f32 / 120.0 - 0.5) * tau / 2.0, long)), if i % 6 == 0 { 1.1 } else { 0.55 }, 0.15);
        }
        for i in 1..48 {
            let lat = (i as f32 / 48.0 - 0.5) * tau / 2.0;
            mesh(&mut (0..=240).map(|j| point(lat, j as f32 / 240.0 * tau)), 0.55, 0.15);
        }
        // Cities on the way around it.
        for i in 0..1400u32 {
            let place = point((chance(i + 900) - 0.5) * 2.9, chance(i + 1700) * tau + spin);
            if faces(place) && place.2 > NEAR {
                let (x, y) = self.see(place);
                if i % 9 == 0 {
                    self.glow((x, y), 0.012, 0.4 * on, 1.0);
                }
                self.flat((x - 0.0012, y), (x + 0.0012, y), (0.7 + chance(i) * 0.6) * on, 1.0, 0.0032);
            }
        }
        // The air above the horizon.
        let far = (cy * cy + cz * cz).sqrt();
        let edge = r / far;
        let sun = self.see((self.half * 0.95, 0.42, 4.0));
        self.glow(sun, 0.42, 0.34 * on, 0.9);
        self.glow(sun, 0.1, 0.9 * on, 1.0);
        let mut last: Option<(f32, f32)> = None;
        for layer in 0..5 {
            let size = r * (1.0 + layer as f32 * 0.006);
            let (sink, ring) = (size * edge, size * (1.0 - edge * edge).sqrt());
            for j in 0..=720 {
                let angle = j as f32 / 720.0 * tau;
                let (up, side) = (angle.cos() * ring, angle.sin() * ring);
                // The circle where the look only touches the planet.
                let point = (side, cy - cy / far * sink - up * cz / far, cz - cz / far * sink + up * cy / far);
                let here = self.see(point);
                if let Some(last) = last.filter(|_| j > 0)
                    && point.2 > NEAR * 3.0
                {
                    self.flat(last, here, [1.35, 0.6, 0.34, 0.2, 0.1][layer] * ease(on), 0.55, 0.0034 + layer as f32 * 0.003);
                }
                last = Some(here);
            }
        }
        // Two satellites on their rings.
        for (i, (size, lean, speed)) in [(1.5, 0.5, 0.35), (2.0, -0.32, -0.22)].into_iter().enumerate() {
            let half = self.half;
            let at = |angle: f32| (angle.cos() * size * half, angle.cos() * lean + angle.sin() * 0.24 - 0.12, 3.0 + angle.sin() * size);
            for j in 0..80 {
                let (a, b) = (at(j as f32 / 80.0 * tau), at((j + 1) as f32 / 80.0 * tau));
                if j % 2 == 0 {
                    self.space(a, b, 0.8, 0.5);
                }
            }
            let ship = at(self.view.clock * speed + i as f32 * 2.0);
            let (x, y) = self.see(ship);
            self.arc((x, y), 0.007, 0.0, tau, 0.95 * on, 1.0, 0.002);
            self.glow((x, y), 0.05, 0.5 * on, 0.8);
            self.arc((x, y), 0.014, self.view.clock, self.view.clock + tau * 0.6, 0.5 * on, 0.6, 0.0012);
        }
    }

    fn hyperspace(&mut self) {
        let tau = std::f32::consts::TAU;
        let (way, clock) = (self.view.way, self.view.clock);
        // The tunnel bends, and the part next to you is always straight.
        let bend = move |z: f32| {
            let much = (z / 6.0).powi(2);
            ((way * 0.22 + z * 0.35).sin() * much * 0.5, (way * 0.17 + z * 0.3).cos() * much * 0.3)
        };
        let stretch = self.half * 1.5;
        let point = move |angle: f32, z: f32| {
            let (x, y) = bend(z);
            (x + angle.cos() * stretch, y + angle.sin() * 0.95, z)
        };
        let step = 0.8;
        let off = way.rem_euclid(step);
        let first = (way / step).floor() as i64;
        for k in 0..19 {
            let z = k as f32 * step - off;
            if z < NEAR {
                continue;
            }
            let number = first + k;
            let strong = number.rem_euclid(5) == 0;
            let count = 42;
            for i in 0..count {
                // Pieces are missing, others in every ring.
                if !strong && chance((number * 71 + i / 3) as u32) < 0.34 {
                    continue;
                }
                let at = |i: i64| i as f32 / count as f32 * tau + z * 0.05;
                self.space(point(at(i), z), point(at(i + 1), z), if strong { 2.1 } else { 1.05 }, if strong { 1.0 } else { 0.35 });
            }
        }
        // Light runs along the walls.
        for i in 0..110u32 {
            let twist = 0.16;
            let deep = 14.0;
            let speed = 1.0 + chance(i + 40) * 1.6;
            let z = NEAR + (chance(i) * deep - way * speed).rem_euclid(deep);
            let angle = chance(i + 500) * tau;
            let long = 0.35 + self.view.speed * 1.1 + chance(i + 90) * 0.7;
            for piece in 0..4 {
                let (a, b) = (z + long * piece as f32 / 4.0, z + long * (piece + 1) as f32 / 4.0);
                self.space(point(angle + a * twist, a), point(angle + b * twist, b), 1.7 * (1.0 - piece as f32 * 0.22), 0.1 + chance(i + 3) * 0.9);
            }
        }
        for i in 0..10 {
            let angle = i as f32 / 10.0 * tau + clock * 0.03;
            for k in 0..14 {
                let (a, b) = (NEAR + k as f32 * 1.05, NEAR + (k + 1) as f32 * 1.05);
                self.space(point(angle + a * 0.16, a), point(angle + b * 0.16, b), 0.75, 0.2);
            }
        }
        let (x, y) = bend(FAR);
        let center = self.see((x, y, FAR));
        self.glow(center, 0.3, 0.3 * part(self.view.start, 0.0, 0.3), 0.6);
        self.glow(center, 0.07, 1.1 * part(self.view.start, 0.0, 0.3), 1.0);
        for i in 0..5 {
            self.arc(center, 0.006 + i as f32 * 0.006, 0.0, tau, (0.95 - i as f32 * 0.17) * part(self.view.start, 0.0, 0.3), 0.9, 0.004);
        }
    }

    /// A long hall at night. Pillars carry pointed arches, candles float between them.
    fn castle(&mut self) {
        let tau = std::f32::consts::TAU;
        let (w, h, spring, top) = (self.half * 1.1, 0.86, -0.18, -1.02);
        let step = 1.7;
        let (way, clock) = (self.view.way * 0.6, self.view.clock);
        let off = way.rem_euclid(step);
        // Half of a pointed arch, from its foot to its tip.
        let arch = |t: f32| (1.0 - (t * tau / 4.0 * 0.86).sin() / (tau / 4.0 * 0.86f32).sin(), 1.0 - (1.0 - t).powf(1.9));
        for k in 0..10 {
            let z = k as f32 * step - off;
            for side in [-1.0f32, 1.0] {
                for (dx, light) in [(0.0, 1.0), (0.055, 0.6), (0.11, 0.85)] {
                    let x = side * (w + dx);
                    self.space((x, h, z), (x, spring, z), light, 0.35);
                    // Across the hall, and along it from pillar to pillar.
                    let count = 9;
                    for i in 0..count {
                        let at = |i: usize| arch(i as f32 / count as f32);
                        let (a, b) = (at(i), at(i + 1));
                        if dx < 0.1 {
                            self.space((x * a.0, spring + (top - spring) * a.1, z), (x * b.0, spring + (top - spring) * b.1, z), light, 0.4);
                        }
                        if dx == 0.0 {
                            for (from, to) in [(z, 1.0), (z + step, -1.0)] {
                                let along = |(a, up): (f32, f32)| (x, spring + (top * 0.72 - spring) * up, from + to * step / 2.0 * (1.0 - a));
                                self.space(along(a), along(b), 0.95, 0.3);
                            }
                        }
                    }
                }
                for (y, wide) in [(h, 0.05), (h - 0.07, 0.03), (spring, 0.045), (spring + 0.06, 0.02)] {
                    self.space((side * (w - wide), y, z), (side * (w + 0.11 + wide), y, z), 1.3, 0.6);
                }
                // Tall windows behind the arches.
                for (dz, light) in [(0.55, 0.8), (0.85, 0.5), (1.15, 0.8)] {
                    self.space((side * w * 1.5, 0.35, z + dz), (side * w * 1.5, -0.55 - if dz == 0.85 { 0.12 } else { 0.0 }, z + dz), light, 0.05);
                }
            }
            // Flagstones.
            self.space((-w, h, z), (w, h, z), 0.6, 0.1);
            self.space((-w, h, z + step / 2.0), (w, h, z + step / 2.0), 0.4, 0.1);
        }
        for i in 0..=8 {
            let x = (-1.0 + i as f32 / 4.0) * w;
            self.space((x, h, NEAR), (x, h, FAR), 0.5, 0.1);
        }
        // Four long tables.
        for x in [-0.62, -0.42, 0.42, 0.62] {
            self.space((x * w, 0.56, 0.9), (x * w, 0.56, FAR), 1.1, 0.7);
        }
        // The ceiling shows the sky.
        for i in 0..170u32 {
            let deep = 12.0;
            let z = 1.0 + (chance(i + 3000) * deep - way * 0.5).rem_euclid(deep);
            let (x, y) = self.see(((chance(i + 3100) - 0.5) * 6.0 * self.half, -1.15 - chance(i + 3200) * 1.4, z));
            let shine = 0.55 + 0.45 * (clock * (0.7 + chance(i) * 2.0) + i as f32).sin();
            self.flat((x - 0.0009, y), (x + 0.0009, y), shine * (1.2 - z / 13.0) * self.comes(z).min(1.4), 0.05 + chance(i) * 0.3, 0.0028);
        }
        for i in 0..96u32 {
            let deep = 9.0;
            let z = 0.55 + (chance(i + 4000) * deep - way).rem_euclid(deep);
            let bob = (clock * (0.35 + chance(i) * 0.4) + i as f32 * 1.7).sin() * 0.025;
            let (x, y) = ((chance(i + 4100) - 0.5) * 1.75 * w, -0.8 + chance(i + 4200) * 0.72 + bob);
            let near = part(z, 0.55, 1.1) * (1.0 - z / (deep + 1.5)) * self.comes(z).min(1.6);
            let (foot, wick) = (self.see((x, y + 0.075, z)), self.see((x, y, z)));
            self.flat(foot, wick, near * 0.65, 0.7, (0.009 / z).clamp(0.0016, 0.01));
            let flicker = 0.8 + 0.2 * (clock * 9.0 + i as f32 * 2.3).sin() * (clock * 5.3 + i as f32).cos();
            let tall = 0.026 / z * flicker;
            let lean = (clock * 1.3 + i as f32).sin() * 0.003 / z;
            self.flat((wick.0, wick.1 - 0.003), (wick.0 + lean, wick.1 - tall), near * 2.4 * flicker, 1.0, (0.006 / z).clamp(0.002, 0.008));
            self.glow((wick.0, wick.1 - tall * 0.5), (0.1 / z).min(0.13), near * 0.62 * flicker, 1.0);
        }
        // A window like a flower at the far end, and a circle of signs around the middle.
        let center = self.see((0.0, -0.05, 16.0));
        let on = ease(part(self.view.start, 0.05, 0.5));
        for i in 0..12 {
            let angle = i as f32 / 12.0 * tau;
            let (sin, cos) = angle.sin_cos();
            self.on.circle((center.0 + cos * 0.03, center.1 + sin * 0.03), 0.013, 0.7 * on, 0.8, 0.0014);
        }
        self.glow(center, 0.34, 0.16 * on, 0.85);
        self.signs(center, 0.33, clock * 0.05, on);
    }

    /// A magic circle: two rings with signs between them and a star.
    fn signs(&mut self, (x, y): (f32, f32), r: f32, turn: f32, on: f32) {
        let tau = std::f32::consts::TAU;
        for (size, light, wide) in [(1.0, 1.0, 0.0022), (0.985, 0.4, 0.0012), (0.87, 0.75, 0.0016)] {
            self.arc((x, y), r * size, turn, turn + tau * on, light * on, 0.95, wide);
        }
        for i in 0..24u32 {
            let angle = turn + i as f32 / 24.0 * tau;
            if i as f32 / 24.0 > on {
                continue;
            }
            let (sin, cos) = angle.sin_cos();
            // Every sign is a few strokes on a small grid that stands on the ring.
            let at = |u: f32, v: f32| (x + cos * r * (0.9 + v * 0.065) - sin * u * r * 0.03, y + sin * r * (0.9 + v * 0.065) + cos * u * r * 0.03);
            let kind = (chance(i + 60) * 5.0) as u32;
            self.flat(at(0.0, 0.0), at(0.0, 1.0), 0.95 * on, 1.0, 0.0018);
            match kind {
                0 => self.flat(at(0.0, 1.0), at(1.0, 0.6), 0.9 * on, 1.0, 0.0018),
                1 => self.flat(at(-0.8, 0.5), at(0.8, 0.5), 0.9 * on, 1.0, 0.0018),
                2 => self.flat(at(0.0, 0.5), at(1.0, 1.0), 0.9 * on, 1.0, 0.0018),
                3 => self.flat(at(-1.0, 0.2), at(0.0, 0.6), 0.9 * on, 1.0, 0.0018),
                _ => self.flat(at(1.0, 0.0), at(0.0, 0.4), 0.9 * on, 1.0, 0.0018),
            }
        }
        for i in 0..6 {
            let at = |i: i32| {
                let (sin, cos) = (-turn * 1.6 + i as f32 / 6.0 * tau).sin_cos();
                (x + cos * r * 0.87, y + sin * r * 0.87)
            };
            self.flat(at(i), at(i + 2), 0.5 * on, 0.7, 0.0014);
        }
    }

    /// Four rays of light.
    fn spark(&mut self, (x, y): (f32, f32), size: f32, light: f32) {
        for (dx, dy, long) in [(1.0, 0.0, 1.0), (0.0, 1.0, 1.5)] {
            for side in [-1.0, 1.0] {
                self.flat((x, y), (x + dx * size * long * side, y + dy * size * long * side), light, 1.0, 0.0018);
            }
        }
        self.glow((x, y), size * 2.4, light * 0.6, 1.0);
    }

    /// The castle has no visor. Two vials tell how much is used, curls stand in the corners and your hand holds a wand.
    fn charm(&mut self) {
        let tau = std::f32::consts::TAU;
        let View { start, alarm, clock, look, hand, .. } = *self.view;
        let hue = |calm: f32| calm + (2.0 - calm) * alarm;
        let beat = 1.0 + alarm * 0.5 * (clock * 5.0).sin();
        let on = ease(part(start, 0.4, 0.85));
        // A line of light opens the door.
        let open = part(start, 0.0, 0.3);
        if open < 1.0 {
            let x = self.half * ease(open).powf(1.6);
            for side in [-x, x] {
                self.flat((side, -0.52), (side, 0.52), 1.4 * (1.0 - open * 0.5), 1.0, 0.006);
            }
        }
        let sway = (-look.0 * 0.012, -look.1 * 0.008);
        for (side, gauge) in [(-1.0, self.view.gauges[0]), (1.0, self.view.gauges[1])] {
            let Some(gauge) = gauge else { continue };
            let (x, y, r) = (side * (self.half - 0.1) + sway.0, 0.24 + sway.1, 0.058);
            let gap = 0.36;
            self.arc((x, y), r, -tau / 4.0 + gap, tau * 0.75 - gap, on * beat, hue(0.6), 0.0026);
            let neck = r * gap.sin();
            for side in [-1.0, 1.0] {
                self.flat((x + side * neck, y - r * gap.cos()), (x + side * neck, y - r - 0.055), on * beat, hue(0.6), 0.0026);
                self.flat((x + side * neck, y - r - 0.055), (x + side * neck * 1.4, y - r - 0.066), on * beat, hue(0.6), 0.0026);
            }
            self.arc((x, y), r * 0.8, tau * 0.52, tau * 0.66, 0.6 * on, hue(0.4), 0.002);
            // What is inside, with a surface that never stands still.
            let level = r * 0.86 * (1.0 - 2.0 * gauge.clamp(0.0, 1.0));
            let mut dy = r * 0.84;
            while dy > level {
                let wide = ((r * 0.86).powi(2) - dy * dy).max(0.0).sqrt();
                self.flat((x - wide, y + dy), (x + wide, y + dy), 0.5 * on * beat, hue(if gauge > 0.85 { 1.7 } else { 0.95 }), 0.0045);
                dy -= 0.0045;
            }
            let wide = ((r * 0.86).powi(2) - level * level).max(0.0).sqrt();
            for i in 0..10 {
                let at = |i: i32| {
                    let u = i as f32 / 5.0 - 1.0;
                    (x + u * wide, y + level + (u * 5.0 + clock * 2.0).sin() * 0.003)
                };
                self.flat(at(i), at(i + 1), 1.2 * on * beat, hue(1.0), 0.0024);
            }
            for i in 0..5u32 {
                let rise = (clock * (0.12 + chance(i) * 0.1) + chance(i + 20)).fract();
                let by = r * 0.8 - rise * (r * 0.8 - level);
                self.on.circle((x + (chance(i + 30) - 0.5) * r * 0.9, y + by), 0.0035, (1.0 - rise) * on, hue(1.0), 0.0014);
            }
        }
        for (x, y) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let corner = (x * (self.half - 0.025) + sway.0, y * 0.472 + sway.1);
            for (wide, flip) in [(0.17, false), (0.085, true)] {
                // A branch that rolls up at its end.
                let mut last = corner;
                for i in 1..=30 {
                    let t = i as f32 / 30.0 * on;
                    let curl = (t - 0.55).max(0.0) * 15.0;
                    let small = 0.022 * (1.0 - part(t, 0.55, 1.0) * 0.7);
                    let (along, across) = (wide * t.min(0.55) / 0.55 + curl.sin() * small, small - curl.cos() * small + (t * 3.0).sin() * 0.008);
                    let (dx, dy) = if flip { (across, along) } else { (along, across) };
                    let next = (corner.0 - x * dx, corner.1 - y * dy);
                    self.flat(last, next, on * beat * 1.05, hue(0.75), 0.0026);
                    last = next;
                }
            }
        }
        for (i, &(x, y, age)) in self.view.trail.iter().enumerate() {
            let fall = age * age * 0.05;
            let at = ((x - 0.5) * 2.0 * self.half + (chance(i as u32 + (x * 997.0) as u32) - 0.5) * 0.03, y - 0.5 + fall);
            self.spark(at, 0.012 * (1.0 - age / 1.2).max(0.0), (1.2 - age).max(0.0));
        }
        if hand.2 > 0.02 {
            let tip = ((hand.0 - 0.5) * 2.0 * self.half, hand.1 - 0.5);
            for (from, to, wide) in [(0.0, 0.055, 0.0045), (0.055, 0.12, 0.0085)] {
                self.flat((tip.0 + from * 0.8, tip.1 + from), (tip.0 + to * 0.8, tip.1 + to), hand.2 * 0.85, hue(0.7), wide);
            }
            self.spark(tip, 0.02 + (clock * 6.0).sin() * 0.005, hand.2 * 1.3);
        }
    }

    /// What is fixed to your head: the glass, its scales and the ring at your hand.
    fn visor(&mut self) {
        let tau = std::f32::consts::TAU;
        let View { start, alarm, clock, look, hand, .. } = *self.view;
        let hue = |calm: f32| calm + (2.0 - calm) * alarm;
        let beat = 1.0 + alarm * 0.5 * (clock * 5.0).sin();
        let edge = self.half;
        // Two plates of light open like eyes.
        let open = part(start, 0.0, 0.3);
        if open < 1.0 {
            let y = 0.52 * ease(open).powf(1.6);
            for (side, light) in [(y, 1.3), (-y, 1.3), (y * 0.9, 0.4), (-y * 0.9, 0.4)] {
                let wide = edge * ease(part(start, 0.0, 0.1));
                self.flat((-wide, side), (wide, side), light * (1.0 - open * 0.4), 0.9, 0.005);
            }
        }
        let on = ease(part(start, 0.42, 0.85));
        let flash = (-((start - 0.86) / 0.05).powi(2)).exp() * 1.2;
        let sway = (-look.0 * 0.012, -look.1 * 0.008);
        for (side, gauge) in [(-1.0, self.view.gauges[0]), (1.0, self.view.gauges[1])] {
            let r = 1.15;
            let at = |angle: f32, r: f32| (side * (edge - 0.022 - 1.15 + angle.cos() * r) + sway.0, angle.sin() * r + sway.1);
            let long = 0.36 * on;
            let mut run = |from: f32, to: f32, r: f32, light: f32, hue: f32, wide: f32| {
                let count = 26;
                for i in 0..count {
                    let angle = |i: usize| from + (to - from) * i as f32 / count as f32;
                    self.flat(at(angle(i), r), at(angle(i + 1), r), light, hue, wide);
                }
            };
            run(-long, long, r, (0.75 + flash) * beat, hue(0.5), 0.002);
            run(-long * 0.5, long * 0.5, r + 0.011, (0.5 + flash) * beat, hue(0.8), 0.0045);
            if let Some(gauge) = gauge {
                // It fills from below.
                run(long, long - 2.0 * long * gauge.clamp(0.0, 1.0), r - 0.012, 1.1 * beat, hue(if gauge > 0.85 { 1.8 } else { 0.95 }), 0.0062);
            }
            for i in 0..=48 {
                let angle = (i as f32 / 24.0 - 1.0) * long;
                let (deep, light) = if i % 8 == 0 { (0.036, 0.95) } else { (0.024, 0.45) };
                self.flat(at(angle, r - 0.02), at(angle, r - deep), (light + flash) * on * beat, hue(0.6), 0.0016);
            }
        }
        // The corners of the glass.
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let corner = (x * (edge - 0.02) + sway.0, y * 0.478 + sway.1);
            let (wide, tall, cut) = (0.2 * on, 0.07 * on, 0.035);
            for (from, to, light, thick) in [
                ((cut, 0.0), (cut + wide, 0.0), 0.95, 0.0028),
                ((0.0, cut), (0.0, cut + tall), 0.95, 0.0028),
                ((cut, 0.0), (0.0, cut), 0.95, 0.0028),
                ((cut + wide + 0.02, 0.0), (cut + wide + 0.05, 0.0), 0.7, 0.006),
                ((cut + wide + 0.065, 0.0), (cut + wide + 0.075, 0.0), 0.7, 0.006),
            ] {
                let place = |(dx, dy): (f32, f32)| (corner.0 - x * dx, corner.1 - y * dy);
                self.flat(place(from), place(to), (light + flash) * on * beat, hue(0.55), thick);
            }
        }
        // A compass that turns with you.
        for i in -40..=40i32 {
            let x = i as f32 * 0.02 - (look.0 * 0.3).rem_euclid(0.02);
            let number = i + (look.0 * 0.3).div_euclid(0.02) as i32;
            let near = 1.0 - (x.abs() / 0.62);
            if near > 0.0 && x.abs() < edge {
                let long = if number.rem_euclid(5) == 0 { 0.018 } else { 0.009 };
                let y = -0.485 + x * x * 0.05;
                self.flat((x, y), (x, y + long), (near * 0.95 + flash) * on * beat, hue(0.7), 0.0018);
            }
        }
        self.flat((-0.008, -0.452), (0.0, -0.462), on * beat, hue(1.0), 0.003);
        self.flat((0.008, -0.452), (0.0, -0.462), on * beat, hue(1.0), 0.003);
        // What you point at.
        if hand.2 > 0.02 {
            let at = ((hand.0 - 0.5) * 2.0 * edge, hand.1 - 0.5);
            for quarter in 0..4 {
                let from = quarter as f32 * tau / 4.0 + clock * 0.7;
                self.arc(at, 0.045, from, from + tau * 0.17, hand.2 * 1.1, hue(0.9), 0.0032);
                let (sin, cos) = (quarter as f32 * tau / 4.0).sin_cos();
                self.flat((at.0 + cos * 0.056, at.1 + sin * 0.056), (at.0 + cos * 0.078, at.1 + sin * 0.078), hand.2 * 0.9, hue(0.6), 0.0022);
            }
            self.glow(at, 0.09, hand.2 * 0.22, hue(0.7));
            self.arc(at, 0.066, -clock * 0.5, -clock * 0.5 + tau * 0.6, hand.2 * 0.5, hue(0.4), 0.0014);
        }
    }

    /// What you and Codex set off.
    fn waves(&mut self) {
        let edge = self.half;
        for wave in &self.view.waves {
            let (x, y) = ((wave.at.0 - 0.5) * 2.0 * edge, wave.at.1 - 0.5);
            let fade = (1.0 - wave.age).powi(2);
            match wave.kind {
                Kind::Touch => {
                    for i in 0..3 {
                        let r = ease(wave.age) * 0.3 - i as f32 * 0.035;
                        if r > 0.0 {
                            self.on.circle((x, y), r, fade * (1.1 - i as f32 * 0.35), 0.9, 0.003);
                        }
                    }
                }
                Kind::Sent => {
                    // The words fly into the depth.
                    let t = ease(wave.age);
                    let size = 0.5 * (1.0 - t);
                    let at = |dx: f32, dy: f32| ((x + dx * edge) * (1.0 - t), y * (1.0 - t) + dy * size * 0.12);
                    for (a, b) in [((-1.0, -1.0), (1.0, -1.0)), ((-1.0, 1.0), (1.0, 1.0)), ((-1.0, -1.0), (-1.0, 1.0)), ((1.0, -1.0), (1.0, 1.0))] {
                        self.flat(at(a.0, a.1), at(b.0, b.1), fade * 1.2, 0.95, 0.003);
                    }
                }
                Kind::Done => {
                    for i in 0..3 {
                        let r = wave.age.powf(1.4) * edge * 1.35 - i as f32 * 0.05;
                        if r > 0.0 {
                            self.on.circle((x, y), r, fade * (1.2 - i as f32 * 0.4), 0.8, 0.005);
                        }
                    }
                }
            }
        }
    }
}

fn circle((x, y): (f32, f32), r: f32, light: f32, hue: f32, wide: f32) -> impl Iterator<Item = Line> {
    let count = ((r * 90.0) as usize).clamp(24, 96);
    let at = move |i: usize| {
        let (sin, cos) = (i as f32 / count as f32 * std::f32::consts::TAU).sin_cos();
        (x + cos * r, y + sin * r)
    };
    (0..count).map(move |i| Line { from: at(i), to: at(i + 1), light, hue, wide })
}

pub fn drawing(view: &View) -> Drawing {
    let (cols, rows) = (view.size.0 as f32, view.size.1 as f32 * view.shape);
    let mut pencil = Pencil { view, half: cols / rows / 2.0, on: Drawing::default() };
    match view.place {
        1 => pencil.orbit(),
        2 => pencil.hyperspace(),
        CASTLE => pencil.castle(),
        _ => pencil.workshop(),
    }
    if view.place == CASTLE {
        pencil.charm();
    } else {
        pencil.visor();
    }
    pencil.waves();
    pencil.on
}

/// Light for every pixel, before anything stands in front of it.
pub struct Glass {
    /// Columns and rows of the window, and pixels of a cell.
    pub size: (usize, usize),
    cell: (usize, usize),
    light: Vec<f32>,
    hue: Vec<f32>,
}

impl Glass {
    pub fn draw(drawing: &Drawing, size: (usize, usize), shape: f32, cell: (usize, usize)) -> Glass {
        let (wide, tall) = (size.0 * cell.0, size.1 * cell.1);
        let mut glass = Glass { size, cell, light: vec![0.0; wide * tall], hue: vec![0.0; wide * tall] };
        let half = size.0 as f32 / (size.1 as f32 * shape) / 2.0;
        let to_x = move |x: f32| (x / half + 1.0) / 2.0 * wide as f32;
        let to_y = move |y: f32| (y + 0.5) * tall as f32;
        for glow in &drawing.glows {
            glass.spot((to_x(glow.at.0), to_y(glow.at.1)), glow.size * tall as f32, (wide, tall), glow);
        }
        for line in &drawing.lines {
            let (a, b) = ((to_x(line.from.0), to_y(line.from.1)), (to_x(line.to.0), to_y(line.to.1)));
            glass.line(a, b, (wide, tall), line);
        }
        glass
    }

    fn spot(&mut self, (x, y): (f32, f32), r: f32, (wide, tall): (usize, usize), glow: &Glow) {
        let clip = |value: f32, most: usize| (value.max(0.0) as usize).min(most);
        for py in clip(y - r, tall)..clip(y + r + 1.0, tall) {
            for px in clip(x - r, wide)..clip(x + r + 1.0, wide) {
                let far = ((px as f32 + 0.5 - x).powi(2) + (py as f32 + 0.5 - y).powi(2)) / (r * r);
                if far < 1.0 {
                    let light = glow.light * (1.0 - far).powi(3);
                    let at = py * wide + px;
                    let old = self.light[at];
                    self.hue[at] = (self.hue[at] * old + glow.hue * light) / (old + light).max(1e-6);
                    self.light[at] = old + light * (1.0 - old * 0.5).max(0.0);
                }
            }
        }
    }

    fn line(&mut self, mut a: (f32, f32), mut b: (f32, f32), (wide, tall): (usize, usize), line: &Line) {
        let steep = (b.1 - a.1).abs() > (b.0 - a.0).abs();
        if steep {
            (a, b) = ((a.1, a.0), (b.1, b.0));
        }
        if a.0 > b.0 {
            std::mem::swap(&mut a, &mut b);
        }
        let (long, across) = if steep { (tall, wide) } else { (wide, tall) };
        let slope = if b.0 - a.0 > 1e-3 { (b.1 - a.1) / (b.0 - a.0) } else { 0.0 };
        let lean = 1.0 / (1.0 + slope * slope).sqrt();
        let half = line.wide * tall as f32 / 2.0;
        let reach = (half / lean + 3.0).ceil() as i32;
        let from = a.0.floor().max(0.0) as usize;
        let to = (b.0.ceil().max(0.0) as usize).min(long);
        for i in from..to.max((from + 1).min(long)) {
            // Its ends are only partly in a pixel.
            let cover = ((i as f32 + 1.0).min(b.0.max(a.0 + 1.0)) - (i as f32).max(a.0)).clamp(0.0, 1.0);
            let middle = a.1 + (i as f32 + 0.5 - a.0).clamp(0.0, b.0 - a.0) * slope;
            let center = middle.floor() as i32;
            for j in center - reach..=center + reach {
                if j < 0 || j >= across as i32 {
                    continue;
                }
                let far = (j as f32 + 0.5 - middle).abs() * lean;
                let core = (half + 0.5 - far).clamp(0.0, 1.0);
                let light = (core + 0.24 * (-far * 0.85).exp()) * line.light * cover;
                if light < 0.01 {
                    continue;
                }
                let at = if steep { i * wide + j as usize } else { j as usize * wide + i };
                let old = self.light[at];
                // The stronger one wins, so lines made of pieces have no knots. Halos add up.
                let new = old.max(light) + old.min(light) * 0.3;
                self.hue[at] = (self.hue[at] * old + line.hue * light) / (old + light);
                self.light[at] = new;
            }
        }
    }

    /// The pixels for some cells: left, top, columns and rows. `clear` tells for each cell of the window how much of the room can be seen there.
    /// Without anything to see there is nothing.
    pub fn cut(&self, (left, top, cols, rows): Area, clear: &[f32]) -> Option<Vec<u8>> {
        let cell = self.cell;
        let wide = self.size.0 * cell.0;
        let mut pixels = Vec::with_capacity((cols * cell.0 + 1) * rows * cell.1);
        let mut any = false;
        for y in top * cell.1..(top + rows) * cell.1 {
            pixels.push(0);
            for col in left..left + cols {
                let here = clear[y / cell.1 * self.size.0 + col];
                let at = y * wide + col * cell.0;
                for x in at..at + cell.0 {
                    let light = self.light[x] * here;
                    // The steps between two shades are mixed, so soft light has no rings.
                    let grain = GRAIN[y % 4][x % 4] as f32 / 16.0;
                    let level = if light < 0.0008 { 0 } else { (((light.min(1.3) / 1.3).powf(0.8) * LIGHTS as f32 + grain) as usize).min(LIGHTS) };
                    let color = if level == 0 {
                        0
                    } else {
                        1 + ((self.hue[x] / 2.0 * (HUES - 1) as f32 + GRAIN[x % 4][(y + 1) % 4] as f32 / 16.0) as usize).min(HUES - 1) * LIGHTS + level - 1
                    };
                    any |= color > 0;
                    pixels.push(color as u8);
                }
            }
        }
        any.then_some(pixels)
    }

    /// The same for one cell, as a letter made of dots, with its hue and how bright it is.
    pub fn dots(&self, (col, row): (usize, usize), clear: f32) -> Option<(char, f32, f32)> {
        const BITS: [[u32; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
        let wide = self.size.0 * self.cell.0;
        let (mut bits, mut most, mut hue, mut sum) = (0, 0.0f32, 0.0, 0.0);
        for (dy, bits_of_row) in BITS.iter().enumerate() {
            for (dx, bit) in bits_of_row.iter().enumerate() {
                let (x, y) = (col * 2 + dx, row * 4 + dy);
                let light = self.light[y * wide + x] * clear;
                if light > 0.16 + GRAIN[y % 4][x % 4] as f32 / 16.0 * 0.4 {
                    bits |= bit;
                }
                most = most.max(light);
                hue += self.hue[y * wide + x] * light;
                sum += light;
            }
        }
        (bits > 0).then(|| (char::from_u32(0x2800 + bits).unwrap_or(' '), hue / sum, most.min(1.0)))
    }
}

/// The colors of the room for a theme: from its first light to its last one, and then to amber.
pub struct Paints {
    colors: Vec<u8>,
    solid: Vec<u8>,
    stops: [[f32; 3]; 4],
    light: bool,
}

impl Paints {
    pub fn new(theme: &Theme, place: usize) -> Paints {
        let palette = &theme.palette;
        let stop = |color: Color| color.channels().map(|value| value as f32);
        // The castle has the light of its candles in every theme.
        let (first, last, alarm) = match (place == CASTLE, theme.light) {
            (true, false) => (Color::rgb(0x7f95e6), Color::rgb(0xffc061), Color::rgb(0xff6a4d)),
            (true, true) => (Color::rgb(0x3f55b0), Color::rgb(0xb06a00), Color::rgb(0xc2361e)),
            (false, light) => (palette.aurora[0], palette.aurora[2], Color::rgb(if light { 0xc25a00 } else { 0xff9d3c })),
        };
        let mut paints = Paints { colors: vec![0; 3], solid: vec![0], stops: [stop(first), stop(last), stop(alarm), stop(alarm)], light: theme.light };
        for hue in 0..HUES {
            for level in 1..=LIGHTS {
                let light = level as f32 / LIGHTS as f32;
                paints.colors.extend(paints.mix(hue as f32 / (HUES - 1) as f32 * 2.0, light).map(|value| value as u8));
                paints.solid.push((light * if theme.light { 200.0 } else { 235.0 }) as u8);
            }
        }
        paints
    }

    pub fn mix(&self, hue: f32, light: f32) -> [f32; 3] {
        let at = (hue.clamp(0.0, 1.999)) as usize;
        // The brightest parts are nearly white.
        let hot = if self.light { 0.0 } else { part(light, 0.6, 1.0) * 0.6 };
        std::array::from_fn(|i| {
            let color = self.stops[at][i] + (self.stops[at + 1][i] - self.stops[at][i]) * (hue - at as f32);
            color + (255.0 - color) * hot
        })
    }

    pub fn png(&self, pixels: &[u8], (cols, rows): (usize, usize)) -> Vec<u8> {
        file((cols * FINE.0, rows * FINE.1), 3, &[(b"PLTE", self.colors.clone()), (b"tRNS", self.solid.clone())], pixels, 4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(place: usize) -> View {
        View {
            place,
            size: (211, 50),
            shape: 2.0,
            way: 7.3,
            clock: 12.0,
            speed: 0.15,
            start: 1.0,
            middle: (0.4, 0.45),
            look: (0.0, 0.0),
            hand: (0.72, 0.3, 1.0),
            trail: (0..14).map(|i| (0.72 - i as f32 * 0.012, 0.3 + (i as f32 * 0.5).sin() * 0.03, i as f32 * 0.08)).collect(),
            alarm: 0.0,
            waves: Vec::new(),
            gauges: [Some(0.35), Some(0.7)],
        }
    }

    /// `WORLD_OUT=<folder> cargo test world` writes them down to look at.
    #[test]
    fn draws_every_place() {
        for (i, place) in PLACES.iter().enumerate() {
            let paints = Paints::new(&Theme::named(""), i);
            for (name, change) in [
                ("rest", (|_| {}) as fn(&mut View)),
                ("left", |view| view.look = (-0.9, 0.4)),
                ("start1", |view| view.start = 0.18),
                ("start2", |view| view.start = 0.45),
                ("alarm", |view| view.alarm = 1.0),
                ("done", |view| view.waves = vec![Wave { at: (0.5, 0.5), age: 0.4, kind: Kind::Done }]),
                ("fast", |view| view.speed = 1.0),
            ] {
                let mut view = view(i);
                change(&mut view);
                let glass = Glass::draw(&drawing(&view), view.size, view.shape, FINE);
                let pixels = glass.cut((0, 0, 211, 50), &vec![1.0; 211 * 50]).unwrap();
                let png = paints.png(&pixels, (211, 50));
                assert!(png.len() < 300_000, "{} {name} {}", place.name, png.len());
                if let Ok(folder) = std::env::var("WORLD_OUT") {
                    std::fs::write(format!("{folder}/{}-{name}.png", place.name), png).unwrap();
                }
            }
        }
    }
}
