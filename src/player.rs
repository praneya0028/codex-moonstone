//! Plays a video right here, with its sound. ffmpeg reads it when it is installed, and it can only open the one file it is given.
//! When the terminal is slower than the video, frames are left out. Nothing ever waits for one.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crate::color::Theme;
use crate::deck::step_back;
use crate::grid::*;
use crate::screen::{Placed, Screen};
use crate::stage::{cell_of, show};
use crate::{keys, launch, paste, pictures, sprite};

type Area = (usize, usize, usize, usize);

const ID: u32 = 0x6d6f_6f6f;
const RATE: usize = 24;
/// Pixels from left to right. The terminal makes it as large as its place.
const WIDEST: f64 = 640.0;
const STEP: f64 = 5.0;
/// Only the file itself: no address, and no playlist that names other files.
const ONLY: [&str; 4] = ["-protocol_whitelist", "file", "-format_whitelist", "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,gif"];
const DIM_MS: f64 = 180.0;
const BEHIND: f64 = 0.8;
const MOST_LISTED: usize = 9;

/// What is known about a file.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Facts {
    seconds: f64,
    /// Pixels.
    across: f64,
    down: f64,
    has_sound: bool,
}

/// One run of ffmpeg, from one moment on.
struct Run {
    child: Child,
    latest: Arc<Mutex<Option<String>>>,
    count: Arc<AtomicUsize>,
    over: Arc<AtomicBool>,
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Run {
    fn start(file: &Path, from: f64, size: (usize, usize), has_sound: bool) -> Option<Run> {
        let mut command = Command::new(launch::find("ffmpeg")?);
        command.args(["-nostdin", "-v", "error"]).args(ONLY).args(["-ss", &format!("{from:.2}"), "-i"]).arg(link(file));
        // Only what is shown keeps the pace of a clock. The way to that place goes as fast as it can.
        command.args(["-map", "0:v:0", "-vf", &format!("fps={RATE},scale={}:{},realtime", size.0, size.1), "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]);
        // Tests are silent.
        if has_sound && std::env::var_os("MOONSTONE_PLAYER").is_none() {
            if cfg!(target_os = "macos") {
                command.args(["-map", "0:a:0", "-af", "arealtime", "-f", "audiotoolbox", "-"]);
            } else {
                command.args(["-map", "0:a:0", "-af", "arealtime", "-f", "pulse", "Moonstone"]);
            }
        }
        let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let mut frames = child.stdout.take()?;
        let run = Run { child, latest: Arc::default(), count: Arc::default(), over: Arc::default() };
        let (latest, count, over) = (run.latest.clone(), run.count.clone(), run.over.clone());
        std::thread::spawn(move || {
            let mut pixels = vec![0; size.0 * size.1 * 3];
            while frames.read_exact(&mut pixels).is_ok() {
                count.fetch_add(1, Ordering::Relaxed);
                // The last one was not fetched yet, so the terminal needs a moment.
                if latest.lock().is_ok_and(|latest| latest.is_some()) {
                    continue;
                }
                let picture = pictures::base64(&sprite::photo(&pixels, size));
                if let Ok(mut latest) = latest.lock() {
                    *latest = Some(picture);
                }
            }
            over.store(true, Ordering::Relaxed);
        });
        Some(run)
    }
}

struct Open {
    file: PathBuf,
    since: i64,
    asking: Option<Receiver<Option<Facts>>>,
    facts: Facts,
    run: Option<Run>,
    /// Where the run began, or where it stands still.
    from: f64,
    /// Where the picture goes and how many pixels it has.
    area: Option<Area>,
    size: (usize, usize),
    last: Option<String>,
    is_new: bool,
    /// What the last frame said about it.
    was_going: bool,
}

impl Open {
    fn position(&self) -> f64 {
        if self.is_over() {
            return self.facts.seconds;
        }
        self.from + self.run.as_ref().map_or(0.0, |run| run.count.load(Ordering::Relaxed) as f64 / RATE as f64)
    }

    fn is_over(&self) -> bool {
        self.run.as_ref().is_some_and(|run| run.over.load(Ordering::Relaxed))
    }

    fn is_going(&self) -> bool {
        self.run.is_some() && !self.is_over()
    }

    fn play(&mut self, from: f64) {
        self.run = None;
        self.from = from.clamp(0.0, (self.facts.seconds - 0.2).max(0.0));
        self.run = Run::start(&self.file, self.from, self.size, self.facts.has_sound);
    }

    /// Stops and goes on. At the end it starts again.
    fn turn(&mut self) {
        let at = self.position();
        match self.run {
            Some(_) if self.is_over() => self.play(0.0),
            Some(_) => (self.run, self.from) = (None, at),
            None => self.play(at),
        }
    }
}

#[derive(Default)]
pub struct Player {
    open: Option<Open>,
    clear: bool,
    /// Where its picture was. Some terminals keep a mark in every cell of it until something is written there.
    pub left: Vec<Placed>,
    frame: Option<Area>,
    bar: Option<(usize, usize, usize)>,
}

impl Player {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The terminal may have lost the picture that stands still.
    pub fn again(&mut self) {
        if let Some(open) = &mut self.open {
            open.is_new = open.last.is_some();
        }
    }

    pub fn is_moving(&self, now: i64) -> bool {
        self.clear
            || self.open.as_ref().is_some_and(|open| open.asking.is_some() || open.is_new || open.is_going() || open.was_going || ((now - open.since) as f64) < DIM_MS + 40.0)
    }

    pub fn area(&self) -> Option<Area> {
        self.open.as_ref()?.area
    }

    pub fn frame(&self) -> Option<Area> {
        self.frame.filter(|_| self.is_open())
    }

    pub fn show(&mut self, file: PathBuf, now: i64) {
        self.shut();
        let (send, asking) = channel();
        let asked = file.clone();
        std::thread::spawn(move || send.send(ask(&asked)));
        self.open = Some(Open {
            file,
            since: now,
            asking: Some(asking),
            facts: Facts::default(),
            run: None,
            from: 0.0,
            area: None,
            size: (0, 0),
            last: None,
            is_new: false,
            was_going: false,
        });
    }

    pub fn shut(&mut self) {
        if let Some(open) = self.open.take() {
            self.clear |= open.last.is_some();
            self.left.extend(open.area.map(placed));
        }
        (self.frame, self.bar) = (None, None);
    }

    pub fn handle(&mut self, input: &[u8]) {
        for part in keys::parts(input) {
            let Some(open) = &mut self.open else { return };
            if let Some(mouse) = keys::mouse(part) {
                let is_in = |(x, y, cols, rows): Area| (x..x + cols).contains(&mouse.x) && (y..y + rows).contains(&mouse.y);
                if mouse.is_left_down() {
                    match (self.bar, self.frame) {
                        (Some((x, y, width)), _) if mouse.y == y && (x..x + width).contains(&mouse.x) => open.play((mouse.x - x) as f64 / width as f64 * open.facts.seconds),
                        (_, Some(frame)) if is_in(frame) && !is_in((frame.0 + frame.2 - 5, frame.1, 4, 1)) => open.turn(),
                        _ => self.shut(),
                    }
                }
                continue;
            }
            let at = open.position();
            match part {
                b" " => open.turn(),
                _ if keys::is_arrow(part, b'C') => open.play(at + STEP),
                _ if keys::is_arrow(part, b'D') => open.play(at - STEP),
                _ if keys::is_escape(part) || keys::is_interrupt(part) || part == b"q" => self.shut(),
                _ => {}
            }
        }
    }

    pub fn paint(&mut self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme, cell: (f64, f64), now: i64) {
        let Some(open) = &mut self.open else { return };
        match open.asking.as_ref().map(Receiver::try_recv) {
            Some(Ok(Some(facts))) => (open.facts, open.asking) = (facts, None),
            Some(Ok(None) | Err(TryRecvError::Disconnected)) => return self.shut(),
            _ => {}
        }
        let Grid { cols, rows, .. } = *canvas;
        step_back(canvas, theme, ((now - open.since) as f64 / DIM_MS).clamp(0.0, 1.0) * BEHIND);
        if open.asking.is_some() {
            return;
        }
        if cols < 40 || rows < 14 {
            return self.shut();
        }
        let (Facts { across, down, .. }, (cell_width, cell_height)) = (open.facts, cell_of(cell));
        let (most_cols, most_rows) = (cols - 8, rows - 7);
        let scale = (most_cols as f64 * cell_width / across).min(most_rows as f64 * cell_height / down);
        let picture = (((across * scale / cell_width).round() as usize).clamp(8, most_cols), ((down * scale / cell_height).round() as usize).clamp(3, most_rows));
        let (wide, tall) = ((picture.0 + 4).max(40).min(cols), picture.1 + 4);
        let (left, top) = ((cols - wide) / 2, (rows - tall) / 2);
        let area = (left + (wide - picture.0) / 2, top + 1, picture.0, picture.1);
        if open.area != Some(area) {
            // A new size of the window needs pictures of another size.
            let fine = (WIDEST / (across * scale)).min(1.0);
            let even = |pixels: f64| ((pixels * fine / 2.0).round() as usize).max(8) * 2;
            open.size = (even(across * scale), even(down * scale));
            let at = open.position();
            self.left.extend(open.area.replace(area).map(placed));
            open.play(at);
        }
        if let Some(run) = &open.run
            && let Ok(mut latest) = run.latest.lock()
            && let Some(picture) = latest.take()
        {
            (open.last, open.is_new) = (Some(picture), true);
        }
        self.frame = Some((left, top, wide, tall));
        let palette = &theme.palette;
        for y in top..top + tall {
            canvas.cells[y * cols + left..y * cols + left + wide].fill(Cell::default());
        }
        let mut put = |x: usize, y: usize, text: &str, style: Cell, room: usize| -> usize {
            let mut cells: Vec<Cell> = screen.cells(text).into_iter().map(|cell| Cell { fg: style.fg, at: style.at, ..cell }).collect();
            cells.truncate(room);
            canvas.cells[y * cols + x..y * cols + x + cells.len()].copy_from_slice(&cells);
            cells.len()
        };
        let quiet = Cell::default().fg(palette.soft);
        let name = open.file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        put(left + 2, top, &name, Cell::default().at(BOLD), wide - 10);
        put(left + wide - 4, top, "×", quiet, 1);
        // Where it is, on a line of light.
        let (at, whole) = (open.position().min(open.facts.seconds), open.facts.seconds);
        let line = top + tall - 2;
        let start = left + 2 + put(left + 2, line, &format!("{} ", clock(at)), quiet, wide - 4);
        let end = format!(" {}", clock(whole));
        let width = (left + wide - 2).saturating_sub(start + end.len());
        let here = (at / whole.max(0.1) * width.saturating_sub(1) as f64).round() as usize;
        for x in 0..width {
            let (ch, color) = match x {
                _ if x == here => ('●', palette.menu),
                _ if x < here => ('━', theme.glow(x as f64 / width as f64 * 0.5)),
                _ => ('─', palette.rule),
            };
            put(start + x, line, ch.encode_utf8(&mut [0; 4]), Cell::default().fg(color), 1);
        }
        put(start + width, line, &end, quiet, end.len());
        self.bar = Some((start, line, width));
        let going = open.is_going();
        open.was_going = going;
        put(left + 2, top + tall - 1, if going { "space pause · ← → 5 seconds · esc close" } else { "space play · ← → 5 seconds · esc close" }, quiet, wide - 4);
    }

    /// Takes its picture away after the end.
    pub fn make_room(&mut self, out: &mut Vec<u8>) {
        if std::mem::take(&mut self.clear) {
            out.extend_from_slice(format!("\x1b_Ga=d,d=I,i={ID},q=2;\x1b\\").as_bytes());
        }
    }

    pub fn place(&mut self, touched: bool, out: &mut Vec<u8>) {
        let Some(open) = &mut self.open else { return };
        let (Some(picture), Some((x, y, cols, rows))) = (&open.last, open.area) else { return };
        if std::mem::take(&mut open.is_new) || touched {
            out.extend_from_slice(format!("\x1b7\x1b[{};{}H", y + 1, x + 1).as_bytes());
            show(ID, picture, cols, rows, out);
            out.extend_from_slice(b"\x1b8");
        }
    }
}

fn placed((x, y, cols, rows): Area) -> Placed {
    Placed { x, y, cols, rows, hash: 0 }
}

/// So a name can never be read as an address or an option.
fn link(file: &Path) -> std::ffi::OsString {
    let mut link = std::ffi::OsString::from("file:");
    link.push(file);
    link
}

fn ask(file: &Path) -> Option<Facts> {
    let mut command = Command::new(launch::find("ffprobe")?);
    command.args(["-v", "error"]).args(ONLY).args(["-show_entries", "stream=codec_type,width,height:stream_side_data=rotation:format=duration", "-of", "default=nw=1"]);
    let output = command.arg(link(file)).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    facts(&String::from_utf8_lossy(&output.stdout))
}

fn facts(text: &str) -> Option<Facts> {
    let value = |name: &str| text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('=')?.parse::<f64>().ok());
    let (across, down) = (value("width")?, value("height")?);
    // Phones film sideways and say so.
    let is_turned = value("rotation").is_some_and(|angle| (angle.abs() / 90.0).round() as i64 % 2 == 1);
    let (across, down) = if is_turned { (down, across) } else { (across, down) };
    let has_sound = text.lines().any(|line| line == "codec_type=audio");
    (across >= 1.0 && down >= 1.0).then_some(Facts { seconds: value("duration").unwrap_or(0.0), across, down, has_sound })
}

fn clock(seconds: f64) -> String {
    let seconds = seconds as u64;
    if seconds >= 3600 { format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60) } else { format!("{}:{:02}", seconds / 60, seconds % 60) }
}

pub fn is_ready() -> bool {
    launch::find("ffmpeg").is_some() && launch::find("ffprobe").is_some()
}

/// The videos in a folder, the newest first.
pub fn videos_in(folder: &Path) -> Vec<PathBuf> {
    let time = |file: &PathBuf| file.metadata().and_then(|meta| meta.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|file| paste::is_video(file)).collect();
    files.sort_by_key(|file| std::cmp::Reverse(time(file)));
    files.truncate(MOST_LISTED);
    files
}

#[cfg(test)]
impl Player {
    /// One that shows its last frame in this place, without ffmpeg.
    pub fn standing(area: Area) -> Player {
        let open = Open {
            file: "/a.mp4".into(),
            since: 0,
            asking: None,
            facts: Facts { seconds: 8.0, across: 16.0, down: 9.0, has_sound: false },
            run: None,
            from: 0.0,
            area: Some(area),
            size: (16, 8),
            last: Some("AAAA".into()),
            is_new: true,
            was_going: false,
        };
        Player { open: Some(open), ..Player::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_a_file_says_about_itself() {
        let with_sound = Facts { seconds: 8.021333, across: 1280.0, down: 720.0, has_sound: true };
        assert_eq!(facts("codec_type=audio\ncodec_type=video\nwidth=1280\nheight=720\nduration=8.021333\n"), Some(with_sound));
        // A phone held upright, and a recording of the screen without sound.
        let upright = Facts { seconds: 3.5, across: 1080.0, down: 1920.0, has_sound: false };
        assert_eq!(facts("codec_type=video\nwidth=1920\nheight=1080\nrotation=-90\nduration=3.5\n"), Some(upright));
        assert_eq!(facts("width=0\nheight=0\n"), None);
        assert_eq!(facts("duration=N/A\n"), None);
        assert_eq!((clock(65.9), clock(3725.0)), ("1:05".into(), "1:02:05".into()));
    }
}
