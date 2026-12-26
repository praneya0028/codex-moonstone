//! Draws the companion as a small picture, for terminals that can show one. Everything is made of a few curves, so it is smooth at any
//! size and takes the colors of the theme.

use std::collections::HashMap;

use crate::color::{Color, Theme};

/// The companion is designed on a field of this size and drawn at any scale.
const FIELD: (f32, f32) = (96.0, 64.0);

type Rgb = [f32; 3];

const INK: Rgb = [0.055, 0.086, 0.149];
const WHITE: Rgb = [1.0, 1.0, 1.0];
const PINK: Rgb = [1.0, 0.62, 0.77];
const GOLD: Rgb = [1.0, 0.78, 0.34];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Eyes {
    #[default]
    Open,
    Closed,
    /// Curved up, when the work is done.
    Happy,
    /// Large, when it needs you.
    Wide,
}

/// One moment of its life, in whole numbers so that equal moments are drawn only once.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Pose {
    /// Where the swing of the body is, in sixty-fourths of a turn.
    pub swing: u8,
    pub eyes: Eyes,
    /// Where it looks, from -2 to 2.
    pub look: i8,
    /// How high it jumps, in pixels of the field.
    pub lift: i8,
    /// The light that circles it while Codex works, in sixty-fourths of a turn.
    pub orbit: Option<u8>,
    /// How much of it has appeared, in sixteenths.
    pub wake: u8,
    /// How far its mouth is open while it talks, from 0 to 3.
    pub mouth: u8,
}

pub struct Picture {
    width: usize,
    height: usize,
    /// Red, green, blue and coverage, already multiplied.
    pixels: Vec<[f32; 4]>,
    scale: f32,
    /// Where the field starts, in pixels.
    corner: (f32, f32),
}

fn rgb(color: Color) -> Rgb {
    color.channels().map(|value| value as f32 / 255.0)
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
}

fn turn(sixty_fourths: u8) -> f32 {
    sixty_fourths as f32 / 64.0 * std::f32::consts::TAU
}

impl Picture {
    /// The field keeps its proportions in cells of any shape and stands in the middle.
    fn new((width, height): (usize, usize), field: (f32, f32)) -> Self {
        let scale = (width as f32 / field.0).min(height as f32 / field.1);
        let corner = ((width as f32 - field.0 * scale) / 2.0, (height as f32 - field.1 * scale) / 2.0);
        Picture { width, height, pixels: vec![[0.0; 4]; width * height], scale, corner }
    }

    /// Fills a shape. `distance` is negative inside it, in units of the field, and `paint` gives a color and how solid it is.
    fn fill(&mut self, (left, top, right, bottom): (f32, f32, f32, f32), distance: impl Fn(f32, f32) -> f32, paint: impl Fn(f32, f32) -> (Rgb, f32)) {
        let (cx, cy) = self.corner;
        let clip = |value: f32, corner: f32, most: usize| ((value * self.scale + corner).max(0.0) as usize).min(most);
        let (x0, x1) = (clip(left - 1.0, cx, self.width), clip(right + 1.0, cx + 1.0, self.width));
        let (y0, y1) = (clip(top - 1.0, cy, self.height), clip(bottom + 1.0, cy + 1.0, self.height));
        for py in y0..y1 {
            for px in x0..x1 {
                let (x, y) = ((px as f32 + 0.5 - cx) / self.scale, (py as f32 + 0.5 - cy) / self.scale);
                let cover = (0.5 - distance(x, y) * self.scale).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let (color, solid) = paint(x, y);
                let alpha = cover * solid.clamp(0.0, 1.0);
                let pixel = &mut self.pixels[py * self.width + px];
                for (old, new) in pixel.iter_mut().zip([color[0], color[1], color[2], 1.0]) {
                    *old = new * alpha + *old * (1.0 - alpha);
                }
            }
        }
    }

    fn oval(&mut self, (x, y): (f32, f32), (rx, ry): (f32, f32), tilt: f32, paint: impl Fn(f32, f32) -> (Rgb, f32)) {
        let (sin, cos) = tilt.sin_cos();
        let most = rx.max(ry);
        let distance = move |px: f32, py: f32| {
            let (dx, dy) = (px - x, py - y);
            let (u, v) = ((dx * cos + dy * sin) / rx, (dy * cos - dx * sin) / ry);
            let size = (u * u + v * v).sqrt();
            // Exact enough near the edge, which is all that counts.
            let slope = ((u / rx).powi(2) + (v / ry).powi(2)).sqrt().max(1e-4);
            if size < 1e-3 { -most } else { (size - 1.0) * size / slope }
        };
        self.fill((x - most, y - most, x + most, y + most), distance, paint);
    }

    /// A line with round ends that can get thinner, through any number of points.
    fn line(&mut self, points: &[(f32, f32)], from: f32, to: f32, paint: impl Fn(f32, f32) -> (Rgb, f32)) {
        let reach = from.max(to);
        let edge =
            |pick: fn(&(f32, f32)) -> f32, least: bool| points.iter().map(pick).fold(if least { f32::MAX } else { f32::MIN }, |a, b| if least { a.min(b) } else { a.max(b) });
        let around = (edge(|p| p.0, true) - reach, edge(|p| p.1, true) - reach, edge(|p| p.0, false) + reach, edge(|p| p.1, false) + reach);
        let count = (points.len() - 1) as f32;
        let distance = |x: f32, y: f32| {
            points
                .windows(2)
                .enumerate()
                .map(|(i, pair)| {
                    let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
                    let (dx, dy) = (bx - ax, by - ay);
                    let at = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
                    let width = from + (to - from) * (i as f32 + at) / count;
                    ((x - ax - dx * at).powi(2) + (y - ay - dy * at).powi(2)).sqrt() - width
                })
                .fold(f32::MAX, f32::min)
        };
        self.fill(around, distance, paint);
    }

    /// A triangle with soft corners.
    fn wedge(&mut self, corners: [(f32, f32); 3], round: f32, paint: impl Fn(f32, f32) -> (Rgb, f32)) {
        let xs = corners.map(|corner| corner.0);
        let ys = corners.map(|corner| corner.1);
        let least = |values: [f32; 3]| values.into_iter().fold(f32::MAX, f32::min) - round;
        let most = |values: [f32; 3]| values.into_iter().fold(f32::MIN, f32::max) + round;
        let distance = move |x: f32, y: f32| {
            let mut inside = [0.0f32; 3];
            let mut near = f32::MAX;
            for i in 0..3 {
                let ((ax, ay), (bx, by)) = (corners[i], corners[(i + 1) % 3]);
                let (dx, dy) = (bx - ax, by - ay);
                inside[i] = dx * (y - ay) - dy * (x - ax);
                let at = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                near = near.min(((x - ax - dx * at).powi(2) + (y - ay - dy * at).powi(2)).sqrt());
            }
            let within = inside.iter().all(|side| *side >= 0.0) || inside.iter().all(|side| *side <= 0.0);
            if within { -near - round } else { near - round }
        };
        self.fill((least(xs), least(ys), most(xs), most(ys)), distance, paint);
    }

    /// The file a terminal takes. It has a palette, because a small picture never makes a key wait.
    pub fn png(&self, wake: f32) -> Vec<u8> {
        let pixels: Vec<[u8; 4]> = (0..self.pixels.len())
            .map(|i| {
                let (x, y) = (i % self.width, i / self.width);
                let [r, g, b, full] = self.pixels[i];
                // It appears from many small points at once.
                let grain = ((x / 3 * 73 + y / 3 * 151) % 97) as f32 / 97.0;
                let alpha = if wake < 1.0 { full * ((wake * 1.6 - grain) * 4.0).clamp(0.0, 1.0) } else { full };
                let byte = |value: f32| (value * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                // Soft light gets a little grain. Without it a palette shows as rings.
                let noise = (52.982_92 * (0.06711056 * x as f32 + 0.00583715 * y as f32).fract()).fract() - 0.5;
                let solid = byte(if (0.004..0.9).contains(&alpha) { alpha + noise * GRAIN } else { alpha });
                if solid == 0 { [0; 4] } else { [byte(r / full), byte(g / full), byte(b / full), solid] }
            })
            .collect();
        let (palette, index) = palette(&pixels);
        let mut rows = Vec::with_capacity(self.height * (self.width + 1));
        for row in index.chunks(self.width.max(1)) {
            rows.push(0);
            rows.extend_from_slice(row);
        }
        let colors = palette.iter().flat_map(|color| [color[0], color[1], color[2]]).collect();
        let solid = palette.iter().map(|color| color[3]).collect();
        file((self.width, self.height), 3, &[(b"PLTE", colors), (b"tRNS", solid)], &rows, 7)
    }
}

const COLORS: usize = 256;
const GRAIN: f32 = 0.022;

/// Colors that are almost the same, and how many pixels have them.
#[derive(Clone, Copy, Default)]
struct Shade {
    count: u32,
    sum: [u32; 4],
}

impl Shade {
    fn mean(&self, part: usize) -> f32 {
        self.sum[part] as f32 / self.count.max(1) as f32
    }
}

/// Up to 256 colors for these pixels and the one of each pixel. The group of colors that spreads most is split until there are enough.
fn palette(pixels: &[[u8; 4]]) -> (Vec<[u8; 4]>, Vec<u8>) {
    let key = |pixel: &[u8; 4]| pixel.iter().fold(0usize, |key, part| key << 5 | (*part >> 3) as usize);
    let mut place: HashMap<usize, u32> = HashMap::new();
    let mut shades: Vec<Shade> = Vec::new();
    let mut shade_of = Vec::with_capacity(pixels.len());
    let mut last = (usize::MAX, 0);
    for pixel in pixels {
        // Neighbors are often the same, so most of them need no search.
        let at = if key(pixel) == last.0 { last.1 } else { *place.entry(key(pixel)).or_insert(shades.len() as u32) };
        last = (key(pixel), at);
        shade_of.push(at);
        if at as usize == shades.len() {
            shades.push(Shade::default());
        }
        let shade = &mut shades[at as usize];
        shade.count += 1;
        for (sum, part) in shade.sum.iter_mut().zip(pixel) {
            *sum += *part as u32;
        }
    }
    // What a group would gain from being split, and in which part.
    let spread = |group: &[u32]| {
        (0..4)
            .map(|part| {
                let (mut count, mut sum, mut square) = (0.0f64, 0.0f64, 0.0f64);
                for &i in group {
                    let (n, mean) = (shades[i as usize].count as f64, shades[i as usize].mean(part) as f64);
                    (count, sum, square) = (count + n, sum + n * mean, square + n * mean * mean);
                }
                (square - sum * sum / count.max(1.0), part)
            })
            .fold((0.0, 0), |most, next| if next.0 > most.0 { next } else { most })
    };
    let all: Vec<u32> = (0..shades.len() as u32).collect();
    let mut groups = vec![(spread(&all), all)];
    while groups.len() < COLORS {
        let Some(at) = (0..groups.len()).filter(|&i| groups[i].1.len() > 1 && groups[i].0.0 > 0.0).max_by(|&a, &b| groups[a].0.0.total_cmp(&groups[b].0.0)) else { break };
        let ((_, part), mut group) = groups.swap_remove(at);
        group.sort_unstable_by(|&a, &b| shades[a as usize].mean(part).total_cmp(&shades[b as usize].mean(part)));
        let (count, sum) = group.iter().fold((0.0, 0.0), |(count, sum), &i| (count + shades[i as usize].count as f64, sum + shades[i as usize].sum[part] as f64));
        let cut = group.partition_point(|&i| (shades[i as usize].mean(part) as f64) < sum / count).clamp(1, group.len() - 1);
        let rest = group.split_off(cut);
        groups.push((spread(&group), group));
        groups.push((spread(&rest), rest));
    }
    let mut color_of = vec![0u8; shades.len()];
    let palette = groups
        .iter()
        .enumerate()
        .map(|(i, (_, group))| {
            let mut sum = Shade::default();
            for &shade in group {
                color_of[shade as usize] = i as u8;
                sum.count += shades[shade as usize].count;
                sum.sum = std::array::from_fn(|part| sum.sum[part] + shades[shade as usize].sum[part]);
            }
            std::array::from_fn(|part| (sum.mean(part) + 0.5) as u8)
        })
        .collect();
    (palette, shade_of.iter().map(|shade| color_of[*shade as usize]).collect())
}

const SUMS: [u32; 256] = {
    let mut sums = [0; 256];
    let mut i = 0;
    while i < 256 {
        let (mut sum, mut bit) = (i as u32, 0);
        while bit < 8 {
            sum = if sum & 1 == 1 { sum >> 1 ^ 0xedb8_8320 } else { sum >> 1 };
            bit += 1;
        }
        sums[i] = sum;
        i += 1;
    }
    sums
};

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |sum: u32, byte| sum >> 8 ^ SUMS[((sum ^ *byte as u32) & 0xff) as usize])
}

/// A PNG file: its size, its kind of pixels, what else belongs to it and its rows, each with a zero in front.
pub fn file(size: (usize, usize), kind: u8, more: &[(&[u8; 4], Vec<u8>)], rows: &[u8], effort: u8) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |name: &[u8; 4], data: &[u8]| {
        png.extend((data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(name);
        png.extend_from_slice(data);
        let sum = crc(&png[start..]);
        png.extend(sum.to_be_bytes());
    };
    let [w, h] = [size.0, size.1].map(|side| (side as u32).to_be_bytes());
    chunk(b"IHDR", &[&w[..], &h[..], &[8, kind, 0, 0, 0]].concat());
    for (name, data) in more {
        chunk(name, data);
    }
    chunk(b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(rows, effort));
    chunk(b"IEND", b"");
    png
}

/// A picture of a video. It has to be ready for the next one, so it is only packed a little.
pub fn photo(pixels: &[u8], size: (usize, usize)) -> Vec<u8> {
    let rows: Vec<u8> = pixels.chunks(size.0 * 3).flat_map(|row| std::iter::once(0).chain(row.iter().copied())).collect();
    file(size, 2, &[], &rows, 1)
}

/// Draws a companion by name.
pub fn companion(name: &str, theme: &Theme, pose: Pose, size: (usize, usize)) -> Picture {
    let mut picture = Picture::new(size, FIELD);
    draw_companion(&mut picture, name, theme, pose);
    picture
}

fn draw_companion(picture: &mut Picture, name: &str, theme: &Theme, pose: Pose) {
    let (body, lit) = (rgb(theme.palette.body), rgb(theme.palette.lit));
    let light = mix(lit, WHITE, 0.35);
    let shade = mix(body, INK, 0.3);
    let swing = turn(pose.swing);
    let float = swing.sin() * 1.3 - pose.lift as f32;
    let glow = rgb(theme.palette.aurora[3]);
    if let Some(orbit) = pose.orbit {
        ring(picture, turn(orbit), glow, float, false);
    }
    if name == "armor" {
        armor(picture, pose, swing, float);
        if let Some(orbit) = pose.orbit {
            ring(picture, turn(orbit), glow, float, true);
        }
        return;
    }
    // Light from the upper left, shade at the lower right.
    let skin = move |x: f32, y: f32| {
        let away = (((x - 36.0) / 58.0).powi(2) + ((y - float - 10.0) / 44.0).powi(2)).sqrt();
        (if away < 0.42 { mix(light, body, away / 0.42) } else { mix(body, shade, (away - 0.42) / 0.75) }, 1.0)
    };
    let solid = |color: Rgb| move |_: f32, _: f32| (color, 1.0);
    let face = match name {
        "cat" | "fox" => {
            let fox = name == "fox";
            for side in [-1.0f32, 1.0] {
                let twitch = if side > 0.0 { (swing * 2.0).sin() * 0.8 } else { 0.0 };
                let x = 48.0 + side * 24.0;
                picture.wedge([(x - 9.0, 24.0 + float), (x + 9.0, 24.0 + float), (x + side * 6.0, 5.0 + float + twitch)], 2.5, skin);
                picture.wedge([(x - 4.0, 22.0 + float), (x + 5.0, 22.0 + float), (x + side * 4.0, 11.0 + float + twitch)], 1.0, solid(if fox { shade } else { PINK }));
            }
            picture.oval((48.0, 37.0 + float), (37.0, 23.0), 0.0, skin);
            if fox {
                for side in [-1.0f32, 1.0] {
                    picture.oval((48.0 + side * 21.0, 49.0 + float), (16.0, 9.5), side * -0.35, |x, y| {
                        (mix(WHITE, lit, 0.12), (1.0 - (((x - 48.0) / 37.0).powi(2) + ((y - 37.0 - float) / 23.0).powi(2))) * 14.0)
                    });
                }
                picture.oval((48.0, 54.0 + float), (12.0, 6.0), 0.0, solid(mix(WHITE, lit, 0.08)));
                picture.oval((48.0, 47.0 + float), (3.6, 2.6), 0.0, solid(INK));
            } else {
                picture.wedge([(46.0, 45.0 + float), (50.0, 45.0 + float), (48.0, 47.2 + float)], 0.9, solid(PINK));
                for (side, tilt) in [(-1.0f32, -1.5f32), (-1.0, 1.8), (1.0, -1.5), (1.0, 1.8)] {
                    picture.line(&[(48.0 + side * 27.0, 46.0 + float + tilt), (48.0 + side * 41.0, 45.0 + float + tilt * 2.6)], 0.55, 0.3, move |_, _| (WHITE, 0.6));
                }
            }
            Face { y: 36.0, apart: 14.5, mouth: if fox { 52.5 } else { 49.5 }, cheeks: if fox { None } else { Some((25.0, 45.0)) } }
        }
        "owl" => {
            for side in [-1.0f32, 1.0] {
                let x = 48.0 + side * 25.0;
                picture.wedge([(x - 9.0, 20.0 + float), (x + 9.0, 20.0 + float), (x + side * 7.0, 5.0 + float)], 2.0, skin);
                // Wings open a little with every swing.
                picture.oval((48.0 + side * (36.0 + swing.sin().max(0.0) * 2.0), 42.0 + float), (7.0, 14.0), side * -0.25, solid(shade));
            }
            picture.oval((48.0, 36.0 + float), (35.0, 25.0), 0.0, skin);
            for side in [-1.0f32, 1.0] {
                picture.oval((48.0 + side * 13.5, 31.0 + float), (13.0, 13.0), 0.0, solid(mix(WHITE, lit, 0.1)));
            }
            for (x, y) in [(40.0, 52.0), (48.0, 55.0), (56.0, 52.0)] {
                picture.line(&[(x - 3.0, y - 1.5 + float), (x, y + 0.8 + float), (x + 3.0, y - 1.5 + float)], 0.9, 0.9, move |_, _| (light, 0.8));
            }
            picture.wedge([(44.8, 38.0 + float), (51.2, 38.0 + float), (48.0, 44.0 + float)], 1.2, solid(GOLD));
            Face { y: 31.0, apart: 12.5, mouth: 0.0, cheeks: None }
        }
        "bunny" => {
            for side in [-1.0f32, 1.0] {
                let lean = side * 0.16 + (swing + side).sin() * 0.05;
                picture.oval((48.0 + side * 14.0, 17.0 + float), (7.0, 16.5), lean, skin);
                picture.oval((48.0 + side * 14.0, 18.0 + float), (3.2, 11.5), lean, solid(PINK));
            }
            picture.oval((48.0, 42.0 + float), (34.0, 20.0), 0.0, skin);
            picture.oval((48.0, 47.0 + float), (2.6, 1.8), 0.0, solid(PINK));
            Face { y: 40.0, apart: 13.5, mouth: 50.5, cheeks: Some((23.5, 47.5)) }
        }
        _ => {
            // The arms trail behind the bell, each a little later than the one before.
            for (i, (x, long)) in [(20.0f32, 21.0f32), (34.0, 24.0), (48.0, 20.0), (62.0, 24.0), (76.0, 21.0)].into_iter().enumerate() {
                let points: Vec<(f32, f32)> = (0..=6)
                    .map(|step| {
                        let down = step as f32 / 6.0;
                        (x + (swing - down * 3.4 + i as f32 * 0.9).sin() * 3.6 * down, 37.0 + float + down * long * (1.0 + swing.cos() * 0.05))
                    })
                    .collect();
                picture.line(&points, 3.3, 1.5, move |_, y| {
                    let down = ((y - 38.0 - float) / 24.0).clamp(0.0, 1.0);
                    (mix(body, light, down * 0.7), 1.0 - down * 0.45)
                });
            }
            // The bell opens and closes a little, the way they swim.
            let breath = swing.cos() * 0.035;
            let (rx, ry) = (41.5 * (1.0 + breath), 32.5 * (1.0 - breath));
            let bell = move |x: f32, y: f32| {
                let (u, v) = ((x - 48.0) / rx, (36.0 + float - y) / ry);
                let dome = if v >= 0.0 { ((u.abs().powf(2.35) + v.powf(2.1)).powf(0.45) - 1.0) * 30.0 } else { f32::MAX };
                let hem = (0..6).map(|i| (((x - 48.0) / (1.0 + breath) - (i as f32 - 2.5) * 13.3).powi(2) + (y - 34.8 - float).powi(2)).sqrt() - 8.0).fold(f32::MAX, f32::min);
                if v >= 0.0 { dome } else { hem }
            };
            picture.fill((4.0, 1.0 + float, 92.0, 46.0 + float), bell, skin);
            picture.oval((30.0, 13.5 + float), (13.0, 4.6), -0.42, move |_, _| (WHITE, 0.5));
            Face { y: 26.5, apart: 13.5, mouth: 34.0, cheeks: Some((24.0, 34.5)) }
        }
    };
    face.draw(picture, pose, float, body);
    if let Some(orbit) = pose.orbit {
        ring(picture, turn(orbit), glow, float, true);
    }
}

/// The colors of the suit. They are its own in every theme.
const PLATE: [Rgb; 3] = [[1.0, 0.42, 0.40], [0.80, 0.11, 0.17], [0.34, 0.03, 0.08]];
const FACE: [Rgb; 3] = [[1.0, 0.93, 0.70], [0.98, 0.74, 0.32], [0.66, 0.40, 0.12]];
const POWER: Rgb = [0.45, 0.83, 1.0];
const CORE_LIGHT: Rgb = [0.90, 0.98, 1.0];

/// The companion in a suit of metal: a helmet, a face of gold, eyes and jets of light.
fn armor(picture: &mut Picture, pose: Pose, swing: f32, float: f32) {
    let y0 = float;
    // Three tones and a sharp edge of light, as on polished metal.
    let metal = move |tones: [Rgb; 3], x: f32, y: f32| {
        let down = ((y - y0 - 3.0) / 44.0).clamp(0.0, 1.0);
        let side = ((x - 48.0) / 44.0).abs();
        let tone = if down < 0.45 { mix(tones[0], tones[1], down / 0.45) } else { mix(tones[1], tones[2], (down - 0.45) / 0.7) };
        mix(tone, tones[2], (side - 0.55).max(0.0) * 1.1 + if x > 48.0 { 0.10 } else { 0.0 })
    };
    let light = |strength: f32| move |_: f32, _: f32| (POWER, strength);
    // Jets: a short pipe and a flame that flickers.
    for (i, x) in [27.0f32, 41.0, 55.0, 69.0].into_iter().enumerate() {
        let flame = 7.5 + (swing * 3.0 + i as f32 * 1.7).sin() * 1.8 + if pose.orbit.is_some() { 3.0 } else { 0.0 };
        let (top, end) = (45.0 + y0, 50.5 + y0);
        picture.line(&[(x, end), (x, end + flame)], 4.6, 0.8, move |_, y| (POWER, 0.6 * (1.0 - (y - end) / (flame + 2.0)).clamp(0.0, 1.0)));
        picture.line(&[(x, end), (x, end + flame * 0.7)], 2.7, 0.7, move |_, y| (mix(CORE_LIGHT, POWER, (y - end) / flame), 1.0 - 0.6 * ((y - end) / flame).clamp(0.0, 1.0)));
        picture.line(&[(x, top - 4.0), (x, end)], 4.0, 3.4, move |px, y| (mix(metal(PLATE, 48.0 + (px - x) * 7.0, y), INK, 0.25), 1.0));
        picture.line(&[(x - 2.6, end), (x + 2.6, end)], 0.8, 0.8, |_, _| (FACE[1], 1.0));
    }
    // Discs at the sides.
    for side in [-1.0f32, 1.0] {
        let x = 48.0 + side * 38.5;
        picture.oval((x, 29.0 + y0), (6.4, 9.0), 0.0, move |px, y| (mix(metal(PLATE, px, y), INK, 0.2), 1.0));
        picture.oval((x + side * 1.2, 29.0 + y0), (2.7, 4.4), 0.0, |_, _| (FACE[1], 1.0));
    }
    // The helmet.
    let shell = move |x: f32, y: f32| {
        let (u, v) = ((x - 48.0) / 37.5, (y - 28.0 - y0) / if y < 28.0 + y0 { 26.0 } else { 21.0 });
        ((u.abs().powf(2.7) + v.abs().powf(2.5)).powf(0.38) - 1.0) * 24.0
    };
    picture.fill((8.0, y0, 88.0, 52.0 + y0), shell, move |x, y| (metal(PLATE, x, y), 1.0));
    picture.fill((8.0, y0, 88.0, 52.0 + y0), move |x, y| shell(x, y).abs() - 0.45, move |x, y| (PLATE[0], if y < 26.0 + y0 && x < 60.0 { 0.55 } else { 0.0 }));
    // The face: a brow that comes down in the middle, straight cheeks and a narrow chin.
    let face = move |x: f32, y: f32| {
        let (u, down) = ((x - 48.0).abs(), y - y0);
        let brow = 14.5 + (6.0 - u * 0.42).max(0.0) * 0.95 - (u - 20.0).max(0.0) * 0.45;
        let wide = if down < 35.0 { 27.0 } else { 27.0 - (down - 35.0) * 1.05 };
        (brow - down).max(u - wide).max(down - 46.0)
    };
    picture.fill((18.0, 8.0 + y0, 78.0, 48.0 + y0), move |x, y| face(x, y) - 1.5, |_, _| (PLATE[2], 0.85));
    picture.fill((18.0, 8.0 + y0, 78.0, 48.0 + y0), face, move |x, y| (metal(FACE, x, y - 9.0), 1.0));
    // Seams and the light on the metal.
    for side in [-1.0f32, 1.0] {
        picture.line(&[(48.0 + side * 15.0, 4.6 + y0), (48.0 + side * 19.5, 11.5 + y0)], 0.55, 0.55, |_, _| (PLATE[2], 0.75));
        picture.line(&[(48.0 + side * 23.5, 38.0 + y0), (48.0 + side * 17.5, 40.6 + y0), (48.0 + side * 13.5, 45.5 + y0)], 0.5, 0.5, |_, _| (FACE[2], 0.75));
    }
    picture.oval((29.0, 9.6 + y0), (10.5, 2.6), -0.42, move |x, y| (WHITE, if shell(x, y) < -1.2 && face(x, y) > 2.0 { 0.45 } else { 0.0 }));
    // The small reactor on the forehead.
    let power = 0.8 + (swing * 2.0).sin() * 0.2;
    picture.oval((48.0, 9.6 + y0), (6.6, 6.0), 0.0, move |x, y| (POWER, (1.0 - ((x - 48.0).powi(2) + (y - 9.6 - y0).powi(2)).sqrt() / 6.6) * power));
    picture.oval((48.0, 9.6 + y0), (3.7, 3.7), 0.0, |_, _| (INK, 0.9));
    picture.oval((48.0, 9.6 + y0), (2.9, 2.9), 0.0, |_, _| (POWER, 1.0));
    picture.oval((48.0, 9.6 + y0), (1.7, 1.7), 0.0, |_, _| (CORE_LIGHT, 1.0));
    // Eyes of light in dark sockets.
    let look = pose.look as f32;
    for side in [-1.0f32, 1.0] {
        let (x, y) = (48.0 + side * 13.2 + look * 0.9, 28.0 + y0);
        match pose.eyes {
            Eyes::Closed => picture.line(&[(x - 5.8, y + 1.6), (x, y + 2.6), (x + 5.8, y + 1.6)], 1.2, 1.2, |_, _| (INK, 0.9)),
            Eyes::Happy => {
                let arc = [(x - 6.2, y + 3.2), (x - 3.2, y - 1.2), (x, y - 2.6), (x + 3.2, y - 1.2), (x + 6.2, y + 3.2)];
                picture.line(&arc, 3.6, 3.6, light(0.35));
                picture.line(&arc, 2.3, 2.3, |_, _| (INK, 1.0));
                picture.line(&arc, 1.3, 1.3, |_, _| (CORE_LIGHT, 1.0));
            }
            Eyes::Open | Eyes::Wide => {
                let large = if pose.eyes == Eyes::Wide { 1.16 } else { 1.0 };
                let (rx, ry) = (7.6 * large, 7.0 * large);
                picture.oval((x, y), (rx + 3.4, ry + 3.4), 0.0, move |px, py| {
                    (POWER, 0.55 * (1.35 - (((px - x) / (rx + 3.4)).powi(2) + ((py - y) / (ry + 3.4)).powi(2)).sqrt() * 1.3))
                });
                picture.oval((x, y), (rx, ry), side * 0.16, |_, _| (INK, 1.0));
                picture.oval((x, y), (rx - 1.1, ry - 1.1), side * 0.16, move |_, py| (mix(CORE_LIGHT, POWER, ((py - y) / ry + 0.6) * 0.75), 1.0));
                picture.oval((x - 2.0, y - 1.9), (2.1, 1.8), 0.0, |_, _| (WHITE, 1.0));
                picture.oval((x + 2.3, y + 2.0), (0.95, 0.9), 0.0, |_, _| (WHITE, 0.95));
            }
        }
    }
    // The mouth: a smile, or bars of light while it talks.
    let (x, y) = (48.0 + look * 0.4, 40.6 + y0);
    if pose.mouth > 0 {
        for (i, high) in [1.0f32, 2.2, 3.0, 2.2, 1.0].into_iter().enumerate() {
            let (bar, high) = (x + (i as f32 - 2.0) * 3.0, high * (0.45 + pose.mouth as f32 * 0.28));
            picture.line(&[(bar, y - high), (bar, y + high)], 1.35, 1.35, |_, _| (INK, 0.9));
            picture.line(&[(bar, y - high), (bar, y + high)], 0.75, 0.75, |_, _| (CORE_LIGHT, 1.0));
        }
    } else {
        let bend = match pose.eyes {
            Eyes::Happy => 2.6,
            Eyes::Wide => 0.0,
            _ => 1.5,
        };
        picture.line(&[(x - 6.0, y - bend * 0.4), (x - 3.0, y + bend * 0.45), (x, y + bend * 0.7), (x + 3.0, y + bend * 0.45), (x + 6.0, y - bend * 0.4)], 0.95, 0.95, |_, _| {
            (INK, 0.9)
        });
    }
}

struct Face {
    y: f32,
    /// Half the way between the eyes.
    apart: f32,
    mouth: f32,
    cheeks: Option<(f32, f32)>,
}

impl Face {
    fn draw(&self, picture: &mut Picture, pose: Pose, float: f32, body: Rgb) {
        let y = self.y + float;
        let look = pose.look as f32;
        let ink = |_: f32, _: f32| (INK, 1.0);
        if let Some((x, y)) = self.cheeks {
            for side in [x, 96.0 - x] {
                picture.oval((side + look * 0.4, y + float), (4.6, 2.7), 0.0, |_, _| (PINK, 0.85));
            }
        }
        for side in [-1.0f32, 1.0] {
            let x = 48.0 + side * self.apart + look;
            match pose.eyes {
                Eyes::Closed => picture.line(&[(x - 4.6, y + 1.0), (x, y + 3.0), (x + 4.6, y + 1.0)], 1.1, 1.1, ink),
                Eyes::Happy => picture.line(&[(x - 4.8, y + 2.6), (x - 2.4, y - 0.8), (x, y - 1.8), (x + 2.4, y - 0.8), (x + 4.8, y + 2.6)], 1.25, 1.25, ink),
                Eyes::Open | Eyes::Wide => {
                    let size = if pose.eyes == Eyes::Wide { 1.14 } else { 1.0 };
                    let (rx, ry) = (6.3 * size, 7.6 * size);
                    picture.oval((x, y), (rx, ry), 0.0, ink);
                    // A little of its own color shines in the lower half, then a large and a small glint.
                    picture.oval((x, y + ry * 0.42), (rx * 0.72, ry * 0.46), 0.0, |_, _| (mix(body, WHITE, 0.15), 0.75));
                    picture.oval((x - 1.9, y - 2.7), (2.5, 2.9), 0.0, |_, _| (WHITE, 1.0));
                    picture.oval((x + 2.4, y + 2.6), (1.2, 1.3), 0.0, |_, _| (WHITE, 0.95));
                }
            }
        }
        if self.mouth > 0.0 {
            let (x, y) = (48.0 + look * 0.6, self.mouth + float);
            match pose.eyes {
                _ if pose.mouth > 0 => picture.oval((x, y + 1.2), (2.6, 0.7 + pose.mouth as f32 * 0.95), 0.0, ink),
                Eyes::Wide => picture.oval((x, y + 1.0), (2.0, 2.4), 0.0, ink),
                Eyes::Happy => picture.fill(
                    (x - 5.0, y - 1.0, x + 5.0, y + 5.0),
                    |px, py| (((px - x) / 4.2).powi(2) + ((py - y) / 4.0).powi(2)).sqrt().mul_add(4.0, -4.0).max(y - py),
                    |_, _| (INK, 1.0),
                ),
                _ => picture.line(&[(x - 3.6, y), (x - 1.9, y + 1.5), (x, y + 0.4), (x + 1.9, y + 1.5), (x + 3.6, y)], 0.8, 0.8, ink),
            }
        }
    }
}

/// A thin circle of light around it with one bright point, behind the body on the far side and in front of it on the near one.
fn ring(picture: &mut Picture, at: f32, glow: Rgb, float: f32, near: bool) {
    let (cx, cy, rx, ry, tilt) = (48.0f32, 33.0 + float, 45.5f32, 13.0f32, -0.2f32);
    let (sin, cos) = tilt.sin_cos();
    let distance = move |x: f32, y: f32| {
        let (dx, dy) = (x - cx, y - cy);
        let (u, v) = ((dx * cos + dy * sin) / rx, (dy * cos - dx * sin) / ry);
        let size = (u * u + v * v).sqrt().max(1e-3);
        let slope = ((u / rx).powi(2) + (v / ry).powi(2)).sqrt().max(1e-4);
        ((size - 1.0) * size / slope).abs() - 0.55
    };
    let paint = move |x: f32, y: f32| {
        let (dx, dy) = (x - cx, y - cy);
        let (u, v) = ((dx * cos + dy * sin) / rx, (dy * cos - dx * sin) / ry);
        let behind = (at - v.atan2(u)).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
        let bright = (1.0 - behind * 1.9).max(0.0).powi(2);
        (mix(glow, WHITE, bright * 0.6), if (v > 0.0) == near { 0.1 + bright * 0.85 } else { 0.0 })
    };
    picture.fill((0.0, 0.0, FIELD.0, FIELD.1), distance, paint);
    if (at.sin() > 0.0) == near {
        let (u, v) = (at.cos() * rx, at.sin() * ry);
        let (x, y) = (cx + u * cos - v * sin, cy + u * sin + v * cos);
        picture.oval((x, y), (4.2, 4.2), 0.0, move |px, py| (glow, 0.5 - ((px - x).powi(2) + (py - y).powi(2)).sqrt() / 8.4));
        picture.oval((x, y), (1.7, 1.7), 0.0, |_, _| (WHITE, 1.0));
    }
}

/// Only its face, in a square of two cells. Few and large shapes, so it is clear at sixteen pixels.
pub fn face(name: &str, theme: &Theme, pose: Pose, size: (usize, usize)) -> Picture {
    // A little room on the right keeps it apart from the words.
    let mut picture = Picture::new(size, (18.0, 16.0));
    picture.corner.0 = 0.0;
    let (body, lit) = (rgb(theme.palette.body), rgb(theme.palette.lit));
    let is_armor = name == "armor";
    // While it thinks, a light runs around it.
    let small = if let Some(orbit) = pose.orbit {
        let (at, glow) = (turn(orbit), if is_armor { POWER } else { rgb(theme.palette.aurora[3]) });
        let circle = |x: f32, y: f32| (((x - 8.0).powi(2) + (y - 8.0).powi(2)).sqrt() - 7.3).abs() - 0.62;
        picture.fill((0.0, 0.0, 16.0, 16.0), circle, move |x, y| {
            let behind = (at - (y - 8.0).atan2(x - 8.0)).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
            let bright = (1.0 - behind * 1.35).max(0.0).powi(2);
            (mix(glow, WHITE, bright * 0.7), 0.12 + bright * 0.88)
        });
        0.76
    } else {
        1.0
    };
    let to = move |x: f32, y: f32| (8.0 + (x - 8.0) * small, 8.0 + (y - 8.0) * small);
    let head = move |x: f32, y: f32| {
        let (u, v) = ((x - 8.0) / (7.5 * small), (y - 8.0) / (7.6 * small));
        ((u.abs().powf(2.6) + v.abs().powf(2.5)).powf(0.39) - 1.0) * 7.5 * small
    };
    if is_armor {
        picture.fill((0.0, 0.0, 16.0, 16.0), head, move |_, y| (mix(PLATE[0], PLATE[1], (y - 1.0) / 6.0), 1.0));
        let plate = move |x: f32, y: f32| {
            let (u, v) = (((x - 8.0) / small).abs(), (y - 8.0) / small);
            ((-3.9 + (u - 3.4).max(0.0) * -0.5) - v).max(u - if v < 2.6 { 5.5 } else { 5.5 - (v - 2.6) * 0.95 }).max(v - 6.3) * small
        };
        picture.fill((0.0, 0.0, 16.0, 16.0), plate, move |_, y| (mix(FACE[0], FACE[1], (y - 3.5) / 6.0), 1.0));
        let (x, y) = to(8.0, 2.3);
        picture.oval((x, y), (1.25 * small, 1.05 * small), 0.0, |_, _| (CORE_LIGHT, 1.0));
    } else {
        picture.fill((0.0, 0.0, 16.0, 16.0), head, move |x, y| (mix(mix(lit, WHITE, 0.3), body, ((x - 5.0).powi(2) + (y - 3.0).powi(2)).sqrt() / 10.0), 1.0));
    }
    let look = pose.look as f32 * 0.3;
    for side in [-1.0f32, 1.0] {
        let (x, y) = to(8.0 + side * 2.75 + look, 7.7);
        let wide = 1.75 * small;
        match pose.eyes {
            Eyes::Closed => picture.line(&[(x - wide, y + 0.3), (x + wide, y + 0.3)], 0.5, 0.5, |_, _| (INK, 1.0)),
            Eyes::Happy => picture.line(&[(x - wide, y + 0.8), (x, y - 0.9), (x + wide, y + 0.8)], 0.62, 0.62, |_, _| (INK, 1.0)),
            Eyes::Open | Eyes::Wide => {
                let tall = if pose.eyes == Eyes::Wide { 2.2 } else { 1.8 } * small;
                picture.oval((x, y), (wide + 0.25, tall + 0.25), 0.0, |_, _| (INK, 1.0));
                let (inner, light) = if is_armor { (0.72, mix(POWER, CORE_LIGHT, 0.55)) } else { (0.4, WHITE) };
                picture.oval((x, y - if is_armor { 0.0 } else { 0.5 }), (wide * inner, tall * inner), 0.0, move |_, _| (light, 1.0));
            }
        }
    }
    let (x, y) = to(8.0 + look * 0.5, 11.9);
    if pose.mouth > 0 {
        picture.oval((x, y), (1.9 * small, (0.45 + pose.mouth as f32 * 0.42) * small), 0.0, |_, _| (INK, 1.0));
        if is_armor {
            picture.oval((x, y), (1.25 * small, (0.1 + pose.mouth as f32 * 0.3) * small), 0.0, |_, _| (POWER, 1.0));
        }
    } else {
        let bend = if pose.eyes == Eyes::Happy { 0.8 } else { 0.35 } * small;
        picture.line(&[(x - 1.8 * small, y - bend), (x, y + bend), (x + 1.8 * small, y - bend)], 0.42, 0.42, |_, _| (INK, 0.95));
    }
    picture
}

const CORE: f32 = 320.0;
/// The steps of one turn. Every ring fits a whole number of its own parts into it, so the last step leads back to the first.
pub const CORE_TURN: usize = 60;
/// The steps in which the companion blinks.
pub const CORE_BLINK: std::ops::Range<usize> = 41..43;
/// How many pictures the start has.
pub const CORE_BOOT: usize = 30;

/// The reactor on the empty screen. `boot` runs from 0 to 1 while its rings come together, `step` turns them.
pub fn core(name: &str, theme: &Theme, boot: f32, step: usize, size: (usize, usize)) -> Picture {
    let mut picture = Picture::new(size, (CORE, CORE));
    let palette = &theme.palette;
    let (body, lit) = (rgb(palette.body), rgb(palette.lit));
    let glow = if theme.light { body } else { mix(body, lit, 0.35) };
    let hot = if theme.light { mix(body, INK, 0.25) } else { mix(lit, WHITE, 0.55) };
    let line = if theme.light { mix(body, INK, 0.1) } else { lit };
    let turn = step as f32 / CORE_TURN as f32;
    let tau = std::f32::consts::TAU;
    // Each part has its own moment in the start.
    let part = |from: f32, to: f32| {
        let t = ((boot - from) / (to - from)).clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    };
    let (rim, arcs, dots, coil, sweep, heart) = (part(0.0, 0.45), part(0.12, 0.6), part(0.2, 0.55), part(0.25, 0.8), part(0.6, 1.0), part(0.45, 0.9));
    let fine = picture.scale;
    let (cx, cy) = picture.corner;
    let soft = |value: f32| (value * fine + 0.5).clamp(0.0, 1.0);
    // How far an angle is inside a part of the circle that starts at 0 and is `long`, in units of the field.
    let inside = |angle: f32, long: f32, r: f32| soft(angle * r) * soft((long - angle) * r);
    for py in 0..picture.height {
        for px in 0..picture.width {
            let (x, y) = ((px as f32 + 0.5 - cx) / fine - CORE / 2.0, (py as f32 + 0.5 - cy) / fine - CORE / 2.0);
            let r = (x * x + y * y).sqrt();
            if r > CORE / 2.0 {
                continue;
            }
            let angle = (y.atan2(x) + tau / 4.0).rem_euclid(tau);
            let band = |from: f32, to: f32| soft(r - from) * soft(to - r);
            let mut layers = [(glow, 0.0f32); 8];
            // Light in the middle.
            layers[0] = (glow, heart * (1.0 - r / 128.0).max(0.0).powf(1.7) * 0.6);
            // The outer scale: a thin circle that draws itself and 72 marks.
            let drawn = soft((rim * tau - angle) * r);
            layers[1] = (line, band(152.0, 153.3) * drawn * 0.6);
            let mark = tau / 72.0;
            let at = (angle - turn * tau / 6.0).rem_euclid(tau);
            let index = (at / mark) as usize;
            let long = index.is_multiple_of(6);
            let from = if long { 139.0 } else { 145.0 };
            layers[2] = (line, band(from, 150.0) * inside(at % mark, 1.4 / r.max(1.0), r) * drawn * if long { 0.95 } else { 0.45 });
            // Three heavy arcs run the other way.
            let third = tau / 3.0;
            let at = (angle + turn * third).rem_euclid(third);
            let wide = third * 0.68 * arcs;
            let edge = 126.0 + (1.0 - arcs) * 14.0;
            layers[3] = (mix(body, hot, at / wide.max(0.01)), band(edge, edge + 5.0) * inside(at, wide, r) * arcs);
            // A light that looks around.
            let behind = (turn * tau - angle).rem_euclid(tau) / tau;
            layers[4] = (glow, band(76.0, 137.0) * (1.0 - behind * 3.2).max(0.0).powi(2) * 0.34 * sweep);
            // Dots, which stand still.
            let gap = tau / 48.0;
            let off = ((angle + gap / 2.0) % gap - gap / 2.0) * r;
            layers[5] = (line, soft(1.15 - (off * off + (r - 115.0).powi(2)).sqrt()) * 0.6 * dots);
            // The coil: ten blocks, and a brighter one that wanders.
            let block = tau / 10.0;
            let at = (angle + block * 0.05).rem_euclid(tau);
            let index = (at / block) as usize;
            let on = (coil * 10.0 - index as f32).clamp(0.0, 1.0);
            let lead = (turn * 10.0 - index as f32).rem_euclid(10.0);
            let bright = (1.0 - lead / 4.0).max(0.0) * sweep;
            layers[6] = (mix(body, hot, 0.25 + bright * 0.75), band(84.0, 104.0) * inside(at % block - block * 0.05, block * 0.9, r) * on * (0.42 + bright * 0.5));
            layers[7] = (hot, band(76.0, 77.6) * soft((coil * tau - angle) * r) * 0.9);
            let pixel = &mut picture.pixels[py * picture.width + px];
            for (color, alpha) in layers {
                if alpha > 0.003 {
                    for (old, new) in pixel.iter_mut().zip([color[0], color[1], color[2], 1.0]) {
                        *old = new * alpha + *old * (1.0 - alpha);
                    }
                }
            }
        }
    }
    if heart > 0.0 {
        // The companion lives in the middle. It is drawn on its own field, larger than usual.
        let large = if name == "armor" { 1.36 } else { 1.22 };
        let mut inner = Picture::new(size, (CORE, CORE));
        inner.corner = (cx + (CORE / 2.0 - FIELD.0 / 2.0 * large) * fine, cy + (CORE / 2.0 - FIELD.1 / 2.0 * large) * fine);
        inner.scale = fine * large;
        let blink = boot < 0.93 || CORE_BLINK.contains(&step);
        let pose = Pose { swing: (step * 128 / CORE_TURN % 64) as u8, eyes: if blink { Eyes::Closed } else { Eyes::Open }, wake: 16, ..Pose::default() };
        draw_companion(&mut inner, name, theme, pose);
        for (old, new) in picture.pixels.iter_mut().zip(&inner.pixels) {
            let alpha = new[3] * heart;
            for (old, new) in old.iter_mut().zip(new) {
                *old = new * heart + *old * (1.0 - alpha);
            }
        }
    }
    picture
}

/// The reactor in small, on a field of 32. The layers of one point, seen from its middle.
fn emblem((x, y): (f32, f32), large: f32, fine: f32, turn: f32, power: f32, body: Rgb, hot: Rgb) -> [(Rgb, f32); 4] {
    let fine = fine * large;
    let r = (x * x + y * y).sqrt() / large;
    let tau = std::f32::consts::TAU;
    let angle = (y.atan2(x) + tau).rem_euclid(tau);
    let soft = |value: f32| (value * fine + 0.5).clamp(0.0, 1.0);
    let band = |from: f32, to: f32| soft(r - from) * soft(to - r);
    let third = tau / 3.0;
    let at = (angle - turn / 3.0).rem_euclid(third);
    [
        (body, (1.0 - r / 15.0).max(0.0).powi(2) * (0.3 + power * 0.45)),
        (body, band(13.4, 14.4) * 0.65),
        (mix(body, hot, 0.5), band(9.6, 11.6) * soft(at * r) * soft((third * 0.66 - at) * r)),
        (hot, soft(3.4 + power * 1.6 - r) * 0.95),
    ]
}

/// Stands next to the title as long as the companion is in the large reactor.
pub fn badge(theme: &Theme, step: usize, size: (usize, usize)) -> Picture {
    let mut picture = Picture::new(size, FIELD);
    let (body, lit) = (rgb(theme.palette.body), rgb(theme.palette.lit));
    let hot = if theme.light { mix(body, INK, 0.2) } else { mix(lit, WHITE, 0.6) };
    let turn = step as f32 / PULSE_TURN as f32 * std::f32::consts::TAU;
    let fine = picture.scale;
    let (cx, cy) = picture.corner;
    for py in 0..picture.height {
        for px in 0..picture.width {
            let at = ((px as f32 + 0.5 - cx) / fine - FIELD.0 / 2.0, (py as f32 + 0.5 - cy) / fine - FIELD.1 / 2.0);
            let pixel = &mut picture.pixels[py * picture.width + px];
            for (color, alpha) in emblem(at, 2.0, fine, turn, 0.5, body, hot) {
                for (old, new) in pixel.iter_mut().zip([color[0], color[1], color[2], 1.0]) {
                    *old = new * alpha + *old * (1.0 - alpha);
                }
            }
        }
    }
    picture
}

pub const PULSE_TURN: usize = 36;
pub const PULSE_LEVELS: usize = 6;

/// Light that swings while something happens. `level` tells how much. With two rows there is room for a small reactor at its end.
pub fn pulse(theme: &Theme, level: usize, step: usize, (cols, rows): (usize, usize), size: (usize, usize)) -> Picture {
    let (wide, tall) = (cols as f32 * 8.0, rows as f32 * 16.0);
    let mut picture = Picture::new(size, (wide, tall));
    let palette = &theme.palette;
    let (body, lit) = (rgb(palette.body), rgb(palette.lit));
    let hot = if theme.light { mix(body, INK, 0.2) } else { mix(lit, WHITE, 0.6) };
    let tau = std::f32::consts::TAU;
    let turn = step as f32 / PULSE_TURN as f32 * tau;
    let ring = if rows > 1 { 40.0 } else { 0.0 };
    let long = wide - ring;
    let power = 0.1 + 0.9 * level as f32 / (PULSE_LEVELS - 1) as f32;
    let middle = tall / 2.0;
    let fine = picture.scale;
    let (cx, cy) = picture.corner;
    let soft = |value: f32| (value * fine + 0.5).clamp(0.0, 1.0);
    let colors: [Rgb; 3] = [hot, body, mix(body, rgb(palette.aurora[2]), 0.6)];
    for px in 0..picture.width {
        let x = (px as f32 + 0.5 - cx) / fine;
        let along = x / long;
        // It grows out of nothing on the left and calms down before the ring.
        let shape = if along < 1.0 { (along * std::f32::consts::PI).sin().max(0.0).powf(1.3) } else { 0.0 };
        let wave = |i: usize| {
            let (length, speed, share) = [(46.0, 1.0, 1.0), (31.0, 2.0, 0.7), (72.0, -1.0, 0.8)][i];
            let swing = (x / length * tau - turn * speed + i as f32 * 1.9).sin() * 0.72 + (x / (length * 0.41) * tau - turn * speed * 2.0).sin() * 0.28;
            (middle + swing * share * power * shape * (middle - 2.0), swing)
        };
        let points = [0, 1, 2].map(|i| (wave(i).0, wave(i).1));
        for py in 0..picture.height {
            let y = (py as f32 + 0.5 - cy) / fine;
            let pixel = &mut picture.pixels[py * picture.width + px];
            let mut add = |color: Rgb, alpha: f32| {
                if alpha > 0.004 {
                    for (old, new) in pixel.iter_mut().zip([color[0], color[1], color[2], 1.0]) {
                        *old = new * alpha + *old * (1.0 - alpha);
                    }
                }
            };
            if shape > 0.0 {
                let fade = shape.sqrt();
                for i in [2, 1, 0] {
                    let off = (y - points[i].0).abs();
                    let strong = [1.0, 0.55, 0.5][i];
                    add(colors[i], (-(off / 2.6).powi(2)).exp() * 0.34 * strong * fade * (0.5 + power * 0.5));
                    add(colors[i], soft([0.62, 0.5, 0.5][i] - off * 0.92) * strong * fade);
                }
            }
            if ring > 0.0 && x > long {
                for (color, alpha) in emblem((x - (wide - 17.0), y - middle), 1.0, fine, turn, power, body, hot) {
                    add(color, alpha);
                }
            }
        }
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes one picture of everything when a file is named, to look at it.
    #[test]
    fn draws_everything() {
        let mut theme = Theme::named("");
        theme.set(Some(Color::rgb(0x24272e)), None);
        let open = Pose { wake: 16, ..Pose::default() };
        let poses = [
            open,
            Pose { swing: 16, orbit: Some(8), look: 2, ..open },
            Pose { swing: 40, orbit: Some(40), ..open },
            Pose { eyes: Eyes::Happy, lift: 3, ..open },
            Pose { eyes: Eyes::Wide, ..open },
            Pose { eyes: Eyes::Closed, ..open },
            Pose { mouth: 3, ..open },
        ];
        for name in ["armor", "jelly", "cat", "owl", "fox", "bunny"] {
            for (i, pose) in poses.into_iter().enumerate() {
                let picture = companion(name, &theme, pose, (192, 128));
                let filled = picture.pixels.iter().filter(|pixel| pixel[3] > 0.5).count();
                assert!(filled > picture.pixels.len() / 5, "{name} {i}: {filled}");
                let png = picture.png(1.0);
                assert!(png.len() > 500 && png.len() < 12_000, "{name}: {}", png.len());
                if let Ok(dir) = std::env::var("SPRITES") {
                    std::fs::write(format!("{dir}/{name}{i}.png"), png).unwrap();
                }
            }
        }
        // The small face: clear, never cut off, and light enough to move while you type.
        for name in ["armor", "jelly"] {
            for pose in [poses[0], Pose { orbit: Some(8), ..open }, Pose { mouth: 3, ..open }] {
                let picture = face(name, &theme, pose, (32, 32));
                let filled = picture.pixels.iter().filter(|pixel| pixel[3] > 0.5).count();
                assert!(filled > 300 && picture.png(1.0).len() < 2200, "{name}: {filled}, {}", picture.png(1.0).len());
            }
        }
        if let Ok(dir) = std::env::var("SPRITES") {
            theme = Theme::named(&std::env::var("THEME").unwrap_or_default());
            theme.set(Some(Color::rgb(if std::env::var("LIGHT").is_ok() { 0xffffff } else { 0x24272e })), None);
            let who = "armor";
            for i in 0..12 {
                std::fs::write(format!("{dir}/boot{i}.png"), core(who, &theme, i as f32 / 11.0, 0, (320, 320)).png(1.0)).unwrap();
                std::fs::write(format!("{dir}/turn{i}.png"), core(who, &theme, 1.0, i * 7, (320, 320)).png(1.0)).unwrap();
                std::fs::write(format!("{dir}/pulse{i}.png"), pulse(&theme, i / 2, i * 2, (36, 2), (288, 32)).png(1.0)).unwrap();
                std::fs::write(format!("{dir}/line{i}.png"), pulse(&theme, i / 2, i * 2, (36, 1), (288, 16)).png(1.0)).unwrap();
            }
            for (what, start, png) in
                [("core", std::time::Instant::now(), core("jelly", &theme, 1.0, 3, (320, 320))), ("pulse", std::time::Instant::now(), pulse(&theme, 3, 3, (36, 2), (288, 32)))]
            {
                let drawn = start.elapsed().as_secs_f64() * 1000.0;
                let size = png.png(1.0).len();
                println!("{what} drawn after {drawn:.1} ms, packed after {:.1} ms, {size} bytes", start.elapsed().as_secs_f64() * 1000.0);
            }
            let start = std::time::Instant::now();
            for i in 0..64 {
                std::hint::black_box(companion("jelly", &theme, Pose { swing: i, orbit: Some(i), ..open }, (192, 128)).png(1.0));
            }
            println!("one picture takes {:.2} ms", start.elapsed().as_secs_f64() * 1000.0 / 64.0);
        }
    }

    #[test]
    fn known_sum() {
        assert_eq!(crc(b"IEND"), 0xae42_6082);
    }
}
