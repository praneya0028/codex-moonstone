//! Sits between Codex and the terminal. Codex's own bytes always pass through unchanged and the look is added right after each frame.

use std::path::PathBuf;

use crate::board::{self, Board};
use crate::chats::{self, Chats};
use crate::color::{Color, Theme};
use crate::deck::Deck;
use crate::grid::*;
use crate::hud;
use crate::keys;
use crate::line::Line;
use crate::map::{Map, Now};
use crate::notes::Notes;
use crate::paint::{Composer, Cursor, Frame, INPUT_COLUMN, MENU_ROWS, Painter};
use crate::persona;
use crate::pictures::{Pictures, base64};
use crate::player::Player;
use crate::screen::{Placed, Screen};
use crate::sidebar::{self, Gauge, Scene, Sidebar, State};
use crate::sides::{self, Side};
use crate::slash::Slash;
use crate::stage::{self, Look, Stage, Wish};
use crate::work::{Chat, Work};

const FRAME_START: &[u8] = b"\x1b[?2026h";
const BACKGROUND: &[u8] = b"\x1b]11;rgb:";
const LONGEST_FACT: usize = 28;
const FACTS_MS: i64 = 1000;
/// Column, row, columns and rows.
type Area = (usize, usize, usize, usize);

const FRAME_END: &[u8] = b"\x1b[?2026l";
/// What a click on one of our words opens or closes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Door {
    Chats,
    Panel,
    Board,
    Deck,
}

fn meets(a: Area, b: Area) -> bool {
    Placed { x: a.0, y: a.1, cols: a.2, rows: a.3, hash: 0 }.meets(b)
}

/// Commands of Codex that show another chat or another part of this one.
pub const ELSEWHERE: [&str; 5] = ["/clear", "/new", "/resume", "/rewind", "/fork"];
const CALM_MS: i64 = 400;
/// After a pause like this the terminal may have been away.
const LONG_AGO_MS: i64 = 3000;
/// The end of a frame can arrive in two halves. If the second one does not come, it was something else.
const HOLD_MS: i64 = 10;
const HALF_MS: i64 = 50;
/// Our own commands: a conversation, and the panel with everything. Codex has none with these names.
pub const TALK: &str = "/talk";
pub const DECK: &str = "/deck";
pub const PLAY: &str = "/play";
pub const PANEL: &str = "/panel";
pub const CHATS: &str = "/chats";
/// It is gone, and says so.
pub const SUIT: &str = "/suit";
pub const STEPS: &str = "/steps";
pub const CHESS: &str = "/chess";
pub const MAP: &str = "/map";
pub const NOTES: &str = "/notes";
/// In the order in which they stand in the list for `/`.
const OWN: [(&str, &str); 9] = [
    (STEPS, "every step in full, or Codex's short rows"),
    (CHESS, "play while Codex works"),
    (MAP, "your project at a glance, its code and what changed"),
    (NOTES, "write and draw next to your chat"),
    (TALK, "speak with your assistant out loud"),
    (PLAY, "a video, right here with its sound"),
    (CHATS, "your earlier chats on the left"),
    (PANEL, "the right side: files and limits"),
    (DECK, "a menu with everything, also Ctrl+K"),
];
/// Pixels of a square of the chess board at most.
const LARGEST_SQUARE: f64 = 110.0;
const DECK_KEY: &str = "Ctrl+K menu";
/// They stand in front of it while their side is closed.
const CHATS_KEY: &str = "/chats left side";
const PANEL_KEY: &str = "/panel right side";
/// Codex shows its own voice in one of the last rows.
const CODEX_VOICE_ROWS: usize = 12;

/// Spoken words that Codex does not have yet, or that are still turning from gray to solid.
#[derive(Clone, Default)]
pub struct Speech {
    pub text: String,
    pub wave: Option<char>,
    /// Letters already painted solid, once Codex has the words.
    pub lit: f64,
    pub sent: Option<Anchor>,
}

pub type Anchor = (usize, usize, Option<usize>);

pub struct Skin {
    pub screen: Screen,
    pub theme: Theme,
    pub painter: Painter,
    pub enabled: bool,
    /// The copy of the screen can no longer be trusted.
    lost: bool,
    pub composer: Option<Composer>,
    pub note: Option<String>,
    pub speech: Option<Speech>,
    pub shown: Grid,
    canvas: Grid,
    painted: Vec<bool>,
    text: Vec<Vec<char>>,
    pending: Vec<u8>,
    /// Since when a frame waits for its other half.
    half_since: Option<i64>,
    colors: [Option<Color>; 2],
    cursor_hidden: bool,
    scrolled_at: i64,
    /// You scrolled, and have sent nothing since.
    is_scrolled: bool,
    /// Frames Codex has finished so far.
    pub frames: u64,
    pub pictures: Pictures,
    pub stage: Stage,
    pub deck: Deck,
    pub sidebar: Sidebar,
    /// The words at the input line that can be clicked: their row, where they start and end, and where they lead.
    marks: Vec<(usize, std::ops::Range<usize>, Door)>,
    /// Columns of the right side on the right. Codex does not know about them.
    pub panel: usize,
    /// Columns of the chats on the left. Codex's first column stands behind them.
    pub left: usize,
    /// Codex's frame count when it got another place. Until its next frame, its text still stands in the old one.
    pub moved_at: Option<u64>,
    /// The edge that you hold or point at.
    pub edge: Option<Side>,
    pub chats: Chats,
    /// Codex uses a command that nobody moves to the right place. It gets its first column back.
    pub is_strange: bool,
    pub player: Player,
    pub work: Work,
    pub board: Board,
    pub slash: Slash,
    pub map: Map,
    pub notes: Notes,
    /// Nobody looks at this window.
    pub is_alone: bool,
    /// Codex has just closed one of our panels, because it has something to ask.
    pub interrupted: bool,
    pub was_writing: bool,
    /// What your assistant is called, and what it calls you.
    pub name: String,
    pub you: String,
    pub has_voice: bool,
    /// Where Codex works.
    pub folder: PathBuf,
    facts_at: i64,
}

impl Skin {
    pub fn new(cols: usize, rows: usize, theme: &str) -> Self {
        Skin {
            screen: Screen::new(cols, rows),
            theme: Theme::named(theme),
            painter: Painter::default(),
            enabled: true,
            lost: false,
            composer: None,
            note: None,
            speech: None,
            shown: Grid::new(cols, rows),
            canvas: Grid::new(cols, rows),
            painted: vec![false; cols * rows],
            text: Vec::new(),
            pending: Vec::new(),
            half_since: None,
            colors: [None, None],
            cursor_hidden: false,
            scrolled_at: i64::MIN / 2,
            is_scrolled: false,
            frames: 0,
            pictures: Pictures::default(),
            stage: Stage::default(),
            deck: Deck::default(),
            sidebar: Sidebar::default(),
            marks: Vec::new(),
            panel: 0,
            left: 0,
            moved_at: None,
            edge: None,
            chats: Chats::default(),
            is_strange: false,
            player: Player::default(),
            work: Work::default(),
            board: Board::default(),
            slash: Slash::default(),
            map: Map::default(),
            notes: Notes::default(),
            is_alone: false,
            interrupted: false,
            was_writing: false,
            name: String::new(),
            you: String::new(),
            has_voice: false,
            folder: PathBuf::new(),
            facts_at: 0,
        }
    }

    /// You are back in this window or tab. All pictures are sent again.
    pub fn come_back(&mut self) {
        self.screen.moved.extend(self.screen.placed.keys());
        self.stage.doubt(true);
        self.pictures.again();
        self.player.again();
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.stage.doubt(true);
        self.screen.resize(cols, rows);
        self.shown = Grid::new(cols, rows);
        self.canvas = Grid::new(cols, rows);
        self.painted = vec![false; cols * rows];
        // What was known about the old window says nothing about the new one.
        self.composer = None;
        self.text.clear();
    }

    /// Keys on their way to Codex. Only looked at, never changed.
    pub fn notice(&mut self, input: &[u8], now: i64) {
        if !keys::is_quiet(input) {
            if now - self.painter.motion.key_at > LONG_AGO_MS {
                self.stage.doubt(false);
            }
            self.painter.motion.key_at = now;
        }
        let has = |text: &[u8]| input.windows(text.len()).any(|part| part == text);
        if [&b"\x1b[<64;"[..], b"\x1b[<65;", b"\x1b[<66;", b"\x1b[<67;", b"\x1b[5~", b"\x1b[6~"].into_iter().any(has) {
            self.scrolled_at = now;
            self.is_scrolled = true;
        }
        if keys::parts(input).into_iter().any(keys::is_enter) {
            self.is_scrolled = false;
            self.work.sent();
            // One of these brings another chat.
            let line = self.line().unwrap_or_default();
            let start = self.composer.map_or(0, |composer| composer.start.min(self.text.len()));
            let is_chosen = |name: &str| self.text[..start].iter().rev().take(MENU_ROWS).any(|row| Line(row).has(&format!("› {name}")));
            if ELSEWHERE.iter().any(|name| line.trim_end() == *name || (line.starts_with('/') && is_chosen(name))) {
                self.sidebar.forget();
                self.chats.forget();
            }
        }
    }

    /// The terminal tells one of its colors, `ESC ] 11 ; rgb:2424/2727/2e2e`. Returns false when Codex has not asked for it.
    pub fn color(&mut self, answer: &[u8]) -> bool {
        let which = usize::from(answer.starts_with(BACKGROUND));
        if let Some(color) = terminal_color(&answer[BACKGROUND.len()..]) {
            self.colors[which] = Some(color);
        }
        let (front, back) = (self.colors[0], self.colors[1]);
        if self.screen.asked == 0 {
            self.theme.set(back, front);
            return false;
        }
        self.screen.asked -= 1;
        self.theme.start(back, front);
        true
    }

    /// The colors a recording or a test starts with.
    pub fn learn(&mut self, answers: &[u8]) {
        for answer in keys::parts(answers) {
            self.screen.asked = 1;
            self.color(answer);
        }
    }

    /// Whether this terminal tells its colors, and whether it can be asked right now.
    pub fn can_ask(&self) -> bool {
        self.enabled && self.colors[1].is_some() && self.screen.alternate && !self.screen.in_frame && !self.is_holding() && self.screen.at_rest()
    }

    pub fn feed(&mut self, bytes: &[u8], now: i64, out: &mut Vec<u8>) {
        let joined;
        let mut data = bytes;
        if !self.pending.is_empty() {
            joined = [std::mem::take(&mut self.pending), bytes.to_vec()].concat();
            data = &joined;
        }
        while let Some(at) = data.windows(FRAME_END.len()).position(|part| part == FRAME_END) {
            let open = self.pass(&data[..at], out);
            let rest = &data[at - open..at];
            self.follow(rest);
            out.extend_from_slice(rest);
            self.frames += 1;
            self.follow(FRAME_END);
            // The terminal shows nothing before the end of a frame. That mark comes with the other half.
            if self.is_half(now) {
                self.half_since.get_or_insert(now);
            } else {
                self.half_since = None;
                self.overlay(now, out);
                out.extend_from_slice(FRAME_END);
            }
            data = &data[at + FRAME_END.len()..];
        }
        // The end of a frame can be cut in two. Hold back what may be its first half.
        let held = (1..FRAME_END.len()).rev().find(|&size| data.ends_with(&FRAME_END[..size])).unwrap_or(0);
        let end = data.len() - held;
        let open = self.pass(&data[..end], out);
        self.pending = data[end - open..].to_vec();
    }

    /// Keeps track of what Codex draws. Its output must always get through, so a fault here only switches the look off.
    /// Hands Codex's output on. Next to our sides it means only the columns it knows about: a place in the window is moved there, and what
    /// clears a line ends at its last column. Returns the size of a sequence at the end that is not complete.
    fn pass(&mut self, data: &[u8], out: &mut Vec<u8>) -> usize {
        let mut rest = data;
        while self.left + self.panel > 0
            && let Some(at) = rest.windows(2).position(|part| part == b"\x1b[")
        {
            let Some(size) = rest[at + 2..].iter().position(|byte| !(0x20..=0x3f).contains(byte)) else {
                self.hand(&rest[..at], out);
                return rest.len() - at;
            };
            let end = at + size + 3;
            self.hand(&rest[..at], out);
            let sequence = self.moved(&rest[at..end]);
            self.follow(&sequence);
            out.extend_from_slice(&sequence);
            rest = &rest[end..];
        }
        let open = usize::from(self.left > 0 && rest.ends_with(b"\x1b"));
        self.hand(&rest[..rest.len() - open], out);
        open
    }

    fn hand(&mut self, text: &[u8], out: &mut Vec<u8>) {
        self.screen.has_jumped = false;
        self.follow(text);
        self.is_strange |= self.is_moved() && self.screen.has_jumped;
        out.extend_from_slice(text);
    }

    /// Codex's first column is not the first one of the window.
    pub fn is_moved(&self) -> bool {
        self.left > 0 && self.screen.alternate && !self.screen.away
    }

    /// The same sequence for the place where Codex stands in the window.
    fn moved(&mut self, sequence: &[u8]) -> Vec<u8> {
        let (body, last) = (&sequence[2..sequence.len() - 1], sequence[sequence.len() - 1]);
        if !self.screen.alternate {
            return sequence.into();
        }
        match last {
            b'K' if body.is_empty() || body == b"0" => match (self.screen.grid.cols - self.panel).saturating_sub(self.screen.cursor().0) {
                0 => Vec::new(),
                left => format!("\x1b[{left}X").into_bytes(),
            },
            b'H' | b'f' if self.is_moved() => {
                let mut numbers = std::str::from_utf8(body).unwrap_or_default().split(';').map(|number| number.parse::<usize>().unwrap_or(1).max(1));
                let (row, column) = (numbers.next().unwrap_or(1), numbers.next().unwrap_or(1));
                format!("\x1b[{row};{}{}", column + self.left, last as char).into_bytes()
            }
            // These know no column. Whatever else a future Codex may send, nobody knows where it would land.
            b'm' | b'J' | b'X' | b'A' | b'B' | b'C' | b'd' | b'n' | b'c' | b'h' | b'l' | b's' | b'u' | b't' | b'q' | b'p' => sequence.into(),
            _ if self.is_moved() && !matches!(body.first(), Some(b'<'..=b'?')) => {
                self.is_strange = true;
                sequence.into()
            }
            _ => sequence.into(),
        }
    }

    fn follow(&mut self, bytes: &[u8]) {
        if !self.lost && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.screen.feed(bytes))).is_err() {
            self.lost = true;
            self.enabled = false;
            self.composer = None;
        }
    }

    pub fn is_holding(&self) -> bool {
        !self.pending.is_empty() || self.half_since.is_some()
    }

    /// Until when what is held back may wait.
    pub fn held_until(&self, now: i64) -> Option<i64> {
        self.is_holding().then(|| self.half_since.map_or(now + HOLD_MS, |since| since + HALF_MS))
    }

    pub fn flush(&mut self, now: i64, out: &mut Vec<u8>) {
        // Half a sequence shows nothing, and its other half has to be moved with it.
        let held = if self.left > 0 { Vec::new() } else { std::mem::take(&mut self.pending) };
        self.follow(&held);
        out.extend_from_slice(&held);
        // When the next frame has begun, its own end is close.
        if self.half_since.take().is_some() && !self.screen.in_frame && self.screen.at_rest() {
            self.overlay(now, out);
            out.extend_from_slice(FRAME_END);
        }
    }

    /// When a paragraph is finished, Codex sometimes draws one or two frames without it, for a hundredth of a second.
    fn is_half(&self, now: i64) -> bool {
        let tail = &self.painter.tail;
        let is_late = self.half_since.is_some_and(|since| now - since >= HALF_MS);
        if tail.chars().count() < 4 || is_late || !self.enabled || !self.screen.alternate || self.painter.motion.is_typing() {
            return false;
        }
        !(0..self.screen.grid.rows).any(|y| self.screen.grid.row(y).iter().map(Cell::column).collect::<String>().contains(tail.as_str()))
    }

    /// A frame of our own, for animations and voice.
    pub fn repaint(&mut self, now: i64, out: &mut Vec<u8>) {
        // Never write into the middle of something Codex is still sending, such as a picture.
        if self.lost || self.screen.in_frame || self.is_holding() || !self.screen.at_rest() {
            return;
        }
        let mut body = Vec::new();
        self.overlay(now, &mut body);
        if !body.is_empty() {
            out.extend_from_slice(FRAME_START);
            out.append(&mut body);
            out.extend_from_slice(FRAME_END);
        }
    }

    /// True while one of the short animations still has frames to show.
    pub fn is_moving(&self, now: i64) -> bool {
        self.enabled
            && (now < self.painter.motion.until
                || self.pictures.is_moving(now)
                || self.deck.is_moving(now)
                || self.player.is_moving(now)
                || !self.is_alone && (self.map.is_moving() || self.panel > 0 && self.board.is_moving(now)))
    }

    fn overlay(&mut self, now: i64, out: &mut Vec<u8>) {
        // Whoever is not drawn in this frame gets no key and no click.
        self.slash.rest();
        if self.lost {
            self.work.rest();
            self.shut_panels();
            self.player.make_room(out);
            return self.stage.clear(out);
        }
        if self.screen.cursor_saved {
            return;
        }
        // Outside its own screen Codex is a guest in your shell. Nothing there is ours to paint or to clean up.
        if !self.screen.alternate {
            self.composer = None;
            self.work.rest();
            self.shut_panels();
            self.painted.fill(false);
            self.stage.forget();
            return self.hide_cursor(out);
        }
        // Codex's own output must always get through, so any fault in here only switches the look off.
        let start = out.len();
        let shown = self.stage.shown;
        let painted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.design(now);
            if self.map.is_open() && self.enabled {
                self.chart();
            }
            self.pictures.make_room(&self.screen, out);
            self.player.make_room(out);
            self.pictures.left.append(&mut self.player.left);
            // The large picture has the stage for itself, and Codex's own pictures come first.
            let mut wishes = std::mem::take(&mut self.painter.wishes);
            let is_ours = self.enabled && !self.screen.away;
            let frame = self.pictures.frame();
            let is_free = |wish: &Wish| !self.pictures.is_open() || (self.is_in_sidebar(wish) && frame.is_some_and(|frame| !meets(wish.area, frame)));
            wishes.retain(|wish| is_ours && is_free(wish) && !self.screen.placed.values().any(|placed| placed.meets(wish.area)));
            let left = self.stage.leave(&wishes, out);
            self.pictures.left.extend(left);
            let areas: Vec<Area> = self.pictures.area().or(self.player.area()).into_iter().chain(wishes.iter().map(|wish| wish.area)).collect();
            let touched = self.emit(&areas, out);
            let (large, wished) = touched.split_at(touched.len() - wishes.len());
            self.pictures.place(large.contains(&true), &mut self.screen, out);
            self.player.place(large.contains(&true), out);
            let is_typing = self.painter.motion.is_typing();
            if self.stage.place(&wishes, wished, &self.theme, self.pictures.cell, is_typing, out) {
                self.painter.motion.follow_up();
            }
            self.hide_cursor(out);
        }));
        if painted.is_err() {
            out.truncate(start);
            self.stage.shown = shown;
            self.stage.clear(out);
            self.enabled = false;
            self.composer = None;
        }
    }

    /// The map has the whole window.
    fn chart(&mut self) {
        let known = self.work.changes(&self.folder.to_string_lossy());
        let fresh = known.unwrap_or_else(|| self.sidebar.changes().into_iter().map(String::from).collect());
        let now = Now { doing: self.work.doing(), is_busy: self.painter.motion.is_busy(), fresh: &fresh };
        self.map.paint(&mut self.canvas, &mut self.screen, &self.theme, &now);
        if self.map.is_open() {
            self.painter.wishes.clear();
            self.pictures.cover = Some((0, 0, self.canvas.cols, self.canvas.rows));
        }
    }

    fn design(&mut self, now: i64) {
        self.composer = None;
        self.canvas.clone_from(&self.screen.grid);
        self.pictures.cover = None;
        self.marks.clear();
        if !self.enabled || self.screen.away {
            self.work.rest();
            return self.shut_panels();
        }
        self.text.resize(self.canvas.rows, Vec::new());
        for (y, text) in self.text.iter_mut().enumerate() {
            text.clear();
            text.extend(self.screen.grid.row(y).iter().map(Cell::column));
        }
        self.painter.hello = self.screen.cells(&persona::greeting(&self.you));
        self.painter.name = self.screen.cells(&self.name);
        let (wide, tall) = stage::cell_of(self.pictures.cell);
        self.painter.shape = tall / wide;
        let (x, y) = self.screen.cursor();
        let cols = self.screen.grid.cols - self.panel;
        let place = self.sidebar_place();
        self.painter.has_sidebar = place.is_some();
        let old_core = self.painter.core_size;
        let frame = Frame {
            source: &self.screen.grid,
            left: self.left,
            cols,
            text: &self.text,
            theme: &self.theme,
            cursor: Cursor { x, y, visible: self.screen.cursor_visible },
            speaking: self.speech.is_some(),
            running: self.screen.running,
            needs_you: self.screen.needs_you,
            calm: now - self.scrolled_at < CALM_MS,
        };
        self.composer = self.painter.paint(&frame, &mut self.canvas, now);
        self.unroll();
        let is_new = self.painter.has_header && self.painter.messages.is_empty();
        if !is_new {
            self.painter.core_size = place;
        }
        if self.painter.core_size.is_some() && old_core.is_some() && self.painter.core_size != old_core {
            self.painter.motion.restart_core();
        }
        self.look_ahead(now);
        // The window can already be smaller than what was planned for it.
        let (wide, tall) = (self.canvas.cols, self.canvas.rows);
        if self.panel > 0 && (self.board.is_on || sidebar::width(wide, tall) > 0) {
            self.fly(cols, is_new);
        } else {
            self.sidebar.close();
        }
        if self.chats.is_focused && self.painter.asking {
            // A question comes first.
            self.chats.leave();
            self.interrupted = true;
        }
        if self.left > 0 && chats::width(wide, tall, 0) > 0 {
            self.chats.paint(&mut self.canvas, &mut self.screen, &self.painter.motion, &self.theme, self.left, now);
            if self.chats.is_waiting() || sidebar::is_building(self.chats.since, self.painter.motion.now) {
                self.painter.motion.look_again();
            }
        } else {
            self.chats.since = None;
            self.chats.leave();
        }
        self.show_edges();
        // In another theme the reactor is drawn again. Until then the one from before stays.
        if !self.painter.core_ready
            && let Some(old) = self.stage.shown[3]
            && self.painter.core_size == Some((old.area.2, old.area.3))
        {
            self.painter.wishes.push(old);
        }
        if self.theme.is_turned() {
            // Codex still picks its colors for the other background.
            for (cell, source) in self.canvas.cells.iter_mut().zip(&self.screen.grid.cells) {
                for (color, native) in [(&mut cell.fg, source.fg), (&mut cell.bg, source.bg)] {
                    if *color == native && color.is_rgb() {
                        *color = color.mirrored();
                    }
                }
            }
        }
        self.pictures.find(&self.screen, self.composer, now);
        self.pictures.find_sent(&self.screen, if self.composer.is_some() { &self.painter.messages } else { &[] });
        self.pictures.move_marks(|y| self.work.row_of(y));
        let Some(composer) = self.composer else {
            // A question comes first.
            self.shut_panels();
            return self.pictures.paint(&mut self.canvas, &mut self.screen, &self.theme, now);
        };
        self.offer(composer);
        let mut top = composer.start;
        if let Some(speech) = self.speech.clone() {
            if speech.sent.is_some_and(|sent| sent != self.anchor()) {
                self.tint(&speech);
            } else {
                top = self.speak(&speech);
                // The box has grown over the rows above it.
                self.painter.wishes.retain(|wish| wish.area.1 + wish.area.3 <= top || wish.area.1 > composer.end);
            }
        }
        let note = self.note.clone().or_else(|| self.hint());
        // While nothing goes on, this is where you learn the one key that leads everywhere.
        let calm = note.is_none() && self.painter.hud && !self.painter.zen && !self.painter.motion.is_busy() && self.is_box_empty();
        let doors = [
            (Door::Chats, CHATS_KEY, self.left == 0 && !self.is_strange && chats::width(wide, tall, 0) > 0),
            (Door::Panel, PANEL_KEY, self.panel == 0 && sidebar::width(wide, tall) > 0),
            (Door::Deck, DECK_KEY, true),
        ];
        let doors: Vec<_> = doors.into_iter().filter(|door| door.2).collect();
        if let Some(note) = note.or_else(|| calm.then(|| doors.iter().map(|door| door.1).collect::<Vec<_>>().join(" · "))) {
            let label = self.screen.cells(&format!(" {note} "));
            // Sometimes Codex has something to say on this line itself. Its faint stars do not count.
            let is_free = self.text[composer.start][composer.left..].iter().take_while(|ch| **ch != '│').all(|ch| ch.is_whitespace() || matches!(ch, '\u{2800}'..='\u{28ff}'));
            if composer.width > label.len() + 2 && is_free {
                let from = composer.left + composer.width - label.len() - 2;
                let first = top * self.canvas.cols + from;
                if calm {
                    let mut x = from + 1;
                    for (door, name, _) in doors {
                        let size = name.chars().count();
                        self.marks.push((top, x..x + size, door));
                        x += size + 3;
                    }
                }
                for (i, cell) in label.into_iter().enumerate() {
                    // This mark only stands there while the microphone is open.
                    let color = if calm {
                        self.theme.palette.soft
                    } else if cell.is('●') {
                        self.theme.palette.bad
                    } else {
                        self.painter.motion.shimmer(&self.theme, i)
                    };
                    self.canvas.cells[first + i] = cell.at(if calm { 0 } else { BOLD }).fg(color);
                }
            }
        }
        self.pictures.paint(&mut self.canvas, &mut self.screen, &self.theme, now);
        if self.deck.is_open() {
            // The right side has them already.
            self.deck.gauges = if self.panel == 0 { self.gauges() } else { Vec::new() };
        }
        if let Some(area) = self.deck.paint(&mut self.canvas, &mut self.screen, &self.theme, &self.painter.motion, &self.you, now) {
            self.clear_stage(self.deck.area());
            if self.painter.pictures {
                self.painter.wishes.push(Wish { look: Look::Companion(self.painter.motion.pose(false)), area });
            } else if let Some(avatar) = self.painter.avatar {
                for (y, cells) in avatar.draw(&self.theme, &self.painter.motion, 1.0).iter().enumerate() {
                    let from = (area.1 + y) * self.canvas.cols + area.0;
                    for (cell, art) in self.canvas.cells[from..].iter_mut().zip(cells).filter(|(_, art)| !art.is(' ') || !art.bg.is_none()) {
                        *cell = Cell { bg: if art.bg.is_none() { cell.bg } else { art.bg }, ..*art };
                    }
                }
            }
            self.pictures.cover = self.deck.area();
        }
        if self.notes.is_open() {
            self.notes.paint(&mut self.canvas, &mut self.screen, &self.theme);
            // The chat goes on next to it, with everything in it.
            if let Some(area) = self.notes.area() {
                self.painter.wishes.retain(|wish| !meets(wish.area, area));
            }
            self.pictures.cover = self.notes.area();
        }
        if self.player.is_open() {
            self.player.paint(&mut self.canvas, &mut self.screen, &self.theme, self.pictures.cell, now);
            self.clear_stage(self.player.frame());
            self.pictures.cover = self.player.frame();
        }
    }

    /// Our commands in the list for `/`.
    fn offer(&mut self, composer: Composer) {
        let typed = if composer.focused && self.speech.is_none() && !self.has_mode(&["NORMAL", "REPLACE"]) { self.line() } else { None };
        let is_ours = composer.left == self.left || self.painter.is_split;
        let all: Vec<_> = OWN.into_iter().filter(|own| own.0 != TALK || self.has_voice).collect();
        let native = self.painter.menu.take();
        let end = native.as_ref().map_or(composer.start, |native| native.top);
        let is_free = end > 0 && self.text[end - 1][composer.left..composer.left + composer.width].iter().all(|ch| ch.is_whitespace() || matches!(ch, '\u{2800}'..='\u{28ff}'));
        self.slash.follow(typed.as_deref().map(str::trim_end).filter(|_| is_ours), &all, native.as_ref(), is_free, (composer.left, composer.width, end));
        self.slash.paint(&mut self.canvas, &mut self.screen, &self.theme, native.as_ref());
        if let Some(area) = self.slash.area() {
            self.painter.wishes.retain(|wish| !meets(wish.area, area));
        }
        if std::mem::replace(&mut self.painter.taken, self.slash.rows()) != self.slash.rows() {
            self.painter.motion.look_again();
        }
    }

    /// Shows the steps of this turn in full, and moves everything else in the chat along with them.
    fn unroll(&mut self) {
        let painter = &mut self.painter;
        let (left, wide) = (self.left, self.canvas.cols - self.left - self.panel);
        if painter.is_split || painter.end == 0 {
            return self.work.rest();
        }
        let mut messages: Vec<(usize, usize)> = painter.messages.iter().filter(|message| message.0 == left).map(|message| (message.2, message.3)).collect();
        messages.sort_unstable_by_key(|message| std::cmp::Reverse(message.0));
        let chat = Chat {
            left,
            wide,
            end: painter.end,
            messages,
            parts: &painter.parts,
            text: &self.text,
            is_whole: painter.has_header,
            needs_you: painter.needs_you,
            has_track: painter.hud && !painter.zen,
        };
        let folder = self.folder.to_string_lossy();
        if !self.work.paint(&mut self.canvas, &mut self.screen, &self.theme, &mut painter.motion, &chat, &folder) {
            return;
        }
        let (end, work) = (painter.end, &self.work);
        let blank = |x: usize, y: usize| self.canvas.cells[y * self.canvas.cols + x].is(' ') && self.canvas.cells[y * self.canvas.cols + x].bg.is_none();
        painter.wishes.retain_mut(|wish| {
            let (x, y, cols, rows) = wish.area;
            if y >= end || x < left || x >= left + wide {
                return true;
            }
            if let Look::Pulse(..) = wish.look {
                // The wave stands above the input box, where the steps leave it a place.
                return (y..y + rows).all(|y| (x..x + cols).all(|x| blank(x, y)));
            }
            let place = work.row_of(y);
            let is_whole = place.is_some_and(|place| (0..rows).all(|row| work.row_of(y + row) == Some(place + row)));
            wish.area.1 = place.unwrap_or(y);
            is_whole
        });
        let is_away = |placed: &Placed| placed.y < end && (0..placed.rows).any(|row| work.row_of(placed.y + row) != Some(placed.y + row));
        if self.screen.placed.values().any(is_away) {
            self.pictures.cover = Some((left, 0, wide, end));
        }
    }

    /// A question from Codex, or another screen, is more important than anything of ours.
    fn shut_panels(&mut self) {
        self.interrupted |= self.deck.is_open() || self.player.is_open() || self.map.is_open() || self.notes.is_open();
        self.was_writing |= self.notes.is_open();
        self.notes.shut();
        self.deck.shut();
        self.map.shut();
        self.player.shut();
    }

    /// An open panel has the stage for itself. Only the reactor on the right side stays, when it stands next to it.
    fn clear_stage(&mut self, panel: Option<Area>) {
        let mut wishes = std::mem::take(&mut self.painter.wishes);
        wishes.retain(|wish| self.is_in_sidebar(wish) && panel.is_some_and(|panel| !meets(wish.area, panel)));
        self.painter.wishes = wishes;
    }

    fn is_in_sidebar(&self, wish: &Wish) -> bool {
        self.panel > 0 && matches!(wish.look, Look::Core(_) | Look::Board(_)) && wish.area.0 >= self.screen.grid.cols - self.panel
    }

    /// Where a click here leads.
    pub fn door(&self, x: usize, y: usize) -> Option<Door> {
        let is_cross = |from: usize, to: usize| y <= 2 && (from..to).contains(&x);
        match () {
            _ if self.panel > 0 && sidebar::is_cross(self.canvas.cols, x, y) => Some(if self.board.is_on { Door::Board } else { Door::Panel }),
            _ if self.left > 0 && is_cross(self.left - 7, self.left - 2) => Some(Door::Chats),
            _ => self.marks.iter().find(|(row, columns, _)| *row == y && columns.contains(&x)).map(|mark| mark.2),
        }
    }

    /// The side whose edge is at this column.
    pub fn edge_at(&self, x: usize) -> Option<Side> {
        let right = if self.board.is_on { Side::Board } else { Side::Panel };
        let sides = [(self.left, Side::Chats), (self.panel, right)];
        sides.into_iter().find(|(wide, side)| *wide > 0 && sides::edge(self.canvas.cols, self.left, self.panel, *side).contains(&x)).map(|side| side.1)
    }

    fn show_edges(&mut self) {
        let now = self.painter.motion.now;
        let (left, right) = (self.chats.since, if self.board.is_on { self.board.since } else { self.sidebar.since });
        // An edge is only there when its side has been drawn.
        let edges = [(left, self.left.wrapping_sub(1), Side::Chats), (right, self.canvas.cols.wrapping_sub(self.panel), Side::Panel)];
        for (since, x, side) in edges {
            if since.is_some() && !sidebar::is_building(since, now) && x < self.canvas.cols {
                let is_lit = self.edge.is_some_and(|edge| (edge == Side::Chats) == (side == Side::Chats));
                sides::grip(&mut self.canvas, &self.theme, x, is_lit);
            }
        }
    }

    /// Columns and rows of the reactor on the right side.
    fn sidebar_place(&self) -> Option<(usize, usize)> {
        let is_there = self.panel > 0 && !self.board.is_on && self.painter.pictures && self.painter.hud;
        is_there.then(|| sidebar::reactor(self.panel, self.screen.grid.rows, self.painter.shape)).flatten()
    }

    /// Draws the right side next to the chat.
    fn fly(&mut self, left: usize, is_new: bool) {
        let painter = &mut self.painter;
        let motion = &painter.motion;
        let mut steps = std::mem::take(&mut painter.steps);
        let newest = painter.messages.iter().filter(|message| message.0 == self.left).max_by_key(|message| message.3);
        let last_line = |&(left, wide, start, end): &(usize, usize, usize, usize)| {
            (start..=end).rev().map(|y| self.text[y][left..left + wide].iter().collect::<String>().trim().to_string()).find(|line| !line.is_empty())
        };
        let message = newest.and_then(last_line);
        let is_this = message.is_some() && self.sidebar.message == message;
        if self.is_scrolled && message.is_some() && !is_this {
            // You look at an earlier turn.
            steps.clear();
        }
        if self.moved_at.is_none_or(|frame| self.frames > frame) {
            self.sidebar.follow(steps, !self.is_scrolled || is_this, motion.since(), motion.now);
            if is_new && !motion.is_busy() {
                self.sidebar.forget();
            } else {
                self.sidebar.belongs(message, self.is_scrolled);
            }
        }
        if self.board.is_on {
            let around = board::Around {
                theme: &self.theme,
                left,
                name: if self.name.is_empty() { "Moonstone" } else { &self.name },
                is_busy: self.painter.motion.is_busy(),
                needs_you: self.painter.needs_you,
                has_pictures: self.painter.pictures,
            };
            if let Some(area) = self.board.paint(&mut self.canvas, &mut self.screen, &mut self.painter.motion, &around) {
                let version = self.board.version;
                if self.stage.board.as_ref().is_none_or(|board| board.0 != version) {
                    let (wide, tall) = stage::cell_of(self.pictures.cell);
                    let fine = (LARGEST_SQUARE / (tall * area.3 as f64 / 8.0)).min(1.0);
                    let size = ((area.2 as f64 * wide * fine).round() as usize, (area.3 as f64 * tall * fine).round() as usize);
                    let picture = self.board.picture(size, self.painter.motion.now, self.painter.motion.still);
                    // While the pieces are drawn in another size, the picture from before fills the place.
                    self.stage.board = picture.map(|picture| (version, base64(&picture))).or(self.stage.board.take());
                }
                // Until its pieces are drawn for the first time, the board is made of letters.
                if let Some((version, _)) = self.stage.board {
                    self.painter.wishes.push(Wish { look: Look::Board(version), area });
                }
            }
            return;
        }
        let state = match () {
            _ if painter.needs_you => State::Asks,
            _ if motion.hearing.is_some() => State::Hears,
            _ if motion.talking => State::Speaks,
            _ if motion.is_busy() => State::Work,
            _ => State::Ready,
        };
        // In a new chat they stand around the large reactor.
        let facts = if painter.core_size.is_some() && is_new { &[] } else { &painter.facts[..] };
        let facts: Vec<_> = facts.iter().filter(|fact| !matches!(fact.0, "MEMORY" | "MODEL")).cloned().collect();
        if self.composer.is_some() {
            self.sidebar.gauges = self.gauges();
        }
        let gauges = if self.painter.core_size.is_some() && is_new { Vec::new() } else { self.sidebar.gauges.clone() };
        let known = self.work.changes(&self.folder.to_string_lossy());
        let scene = Scene {
            theme: &self.theme,
            left,
            name: if self.name.is_empty() { "Moonstone" } else { &self.name },
            state,
            is_new,
            reactor: self.painter.core_size,
            blocks: self.painter.avatar.filter(|_| !self.painter.pictures),
            facts: &facts,
            gauges: &gauges,
            has_steps: self.work.is_there(),
            changes: known.as_deref(),
        };
        let place = self.sidebar.paint(&mut self.canvas, &mut self.screen, &self.painter.motion, &scene);
        if self.sidebar.is_opening(self.painter.motion.now) {
            self.painter.motion.look_again();
        }
        if let Some(area) = place
            && let Some(step) = self.painter.motion.core(self.painter.core_ready)
        {
            self.painter.wishes.push(Wish { look: Look::Core(step as u8), area });
        }
    }

    /// Gets ready what the reactor and the facts need for the next frame.
    fn look_ahead(&mut self, now: i64) {
        if let Some(size) = self.painter.core_size {
            self.painter.core_ready = self.stage.is_core_ready(&self.theme, self.pictures.cell, size);
            if !self.painter.core_ready {
                self.painter.motion.look_again();
            }
            // The other one follows without haste, so neither /clear nor your first message has to wait for it.
            if let Some(place) = self.sidebar_place() {
                let other = if size == place { self.painter.large_core } else { Some(place) };
                if let Some(other) = other {
                    self.stage.prepare_core(&self.theme, self.pictures.cell, other);
                }
            }
        } else {
            self.painter.core_ready = false;
            if !self.painter.messages.is_empty() && sidebar::width(self.canvas.cols, self.canvas.rows) == 0 {
                self.stage.drop_core();
            }
            if self.panel == 0 {
                return;
            }
        }
        if now - self.facts_at < FACTS_MS && !self.painter.facts.is_empty() {
            return;
        }
        self.facts_at = now;
        let facts = hud::facts(self.painter.model(), &self.folder, self.has_voice);
        self.painter.facts = facts.into_iter().map(|(label, value)| (label, self.screen.cells(&shortened(&value)))).collect();
    }

    pub fn anchor(&self) -> Anchor {
        let (x, y) = self.screen.cursor();
        (x, y, self.composer.map(|composer| composer.start))
    }

    /// The gray speech has its own wave at the end, so the real cursor is hidden while it shows.
    fn hide_cursor(&mut self, out: &mut Vec<u8>) {
        if std::mem::take(&mut self.screen.cursor_changed) {
            self.cursor_hidden = false;
        }
        let waiting = self.speech.as_ref().is_some_and(|speech| speech.sent.is_none_or(|sent| sent == self.anchor()));
        let hide = (waiting && self.composer.is_some()
            || self.pictures.is_open()
            || self.deck.is_open()
            || self.player.is_open()
            || self.map.is_open()
            || self.notes.is_open()
            || self.chats.is_focused)
            && self.screen.cursor_visible;
        if hide != self.cursor_hidden {
            self.cursor_hidden = hide;
            if hide {
                out.extend_from_slice(b"\x1b[?25l");
            } else if self.screen.cursor_visible {
                out.extend_from_slice(b"\x1b[?25h");
            }
        }
    }

    /// Draws the words where Codex will put them, growing the box upwards when they need more lines.
    fn speak(&mut self, speech: &Speech) -> usize {
        let composer = self.composer.expect("only called with an input box");
        let Composer { start, end, left, width, .. } = composer;
        let cols = self.canvas.cols;
        let (cursor_x, cursor_y) = self.screen.cursor();
        let take = |y: usize, from: usize, to: usize| self.canvas.cells[y * cols + from..y * cols + to.max(from)].to_vec();
        let blank = |cell: &Cell| cell.is(' ') && cell.width > 0;
        let mut lines: Vec<Vec<Cell>> = (start + 1..cursor_y).map(|y| take(y, left, left + width)).collect();
        let mut after: Vec<Cell> = Vec::new();
        let trim = |cells: &mut Vec<Cell>| {
            while cells.last().is_some_and(blank) {
                cells.pop();
            }
        };
        for y in cursor_y..end {
            let from = if y == cursor_y { cursor_x } else { left + INPUT_COLUMN };
            for x in from..left + width {
                let (cell, source) = (self.canvas.cells[y * cols + x], self.screen.grid.cells[y * cols + x]);
                let is_cut = x == from && cell.width == 0;
                after.push(if source.has(DIM) || is_cut { Cell::default() } else { cell });
            }
            trim(&mut after);
            if y + 1 < end {
                after.push(Cell::default());
            }
        }
        trim(&mut after);

        // The newest letters start darker and settle into gray.
        let ink = self.theme.palette.speech;
        let words = if speech.text.is_empty() { Vec::new() } else { self.screen.cells(&self.spaced(&speech.text)) };
        let count = words.len();
        let mut cells: Vec<Cell> = words
            .into_iter()
            .enumerate()
            .map(|(i, cell)| {
                let back = count - 1 - i;
                let fresh = speech.wave.is_some() && self.theme.background.is_some() && back < 6;
                cell.fg(if fresh { Color(ink.0 - (6 - back as u32) * 8 * 0x01_0101) } else { ink })
            })
            .collect();
        cells.extend(speech.wave.map(|wave| Cell::of(wave).at(BOLD).fg(self.painter.motion.shimmer(&self.theme, count))));
        cells.append(&mut after);

        let indent = vec![Cell::default(); INPUT_COLUMN];
        let mut line = take(cursor_y, left, cursor_x);
        let mut i = 0;
        while i < cells.len() {
            // A line can break at a space, at any wide character and inside a word that is longer than the box.
            let mut next = i + (cells[i].width as usize).max(1);
            if !self.screen.is_ideograph(cells[i]) && !blank(&cells[i]) {
                while next < cells.len() && !self.screen.is_ideograph(cells[next]) && !blank(&cells[next]) && next - i + INPUT_COLUMN + 1 < width {
                    next += 1;
                }
            }
            next = next.min(cells.len());
            let word = &cells[i..next];
            if line.len() + word.len() > width - 1 && line.len() > INPUT_COLUMN {
                lines.push(std::mem::replace(&mut line, indent.clone()));
            }
            if !blank(&word[0]) || line.len() > INPUT_COLUMN || lines.is_empty() {
                line.extend_from_slice(word);
            }
            i = next;
        }
        lines.push(line);

        let visible = &lines[lines.len().saturating_sub(end - 1)..];
        let top = start.min(end - 1 - visible.len());
        // Pictures above the text stay where they are, so with those the box cannot grow.
        if composer.mark > start + 1 && top != start {
            return start;
        }
        // Something that cannot be repainted is in the way. The words still arrive when the key is let go.
        let taken = |y: usize| !(start + 1..composer.mark).contains(&y) && self.screen.placed.values().any(|placed| (placed.y..placed.y + placed.rows).contains(&y));
        if self.screen.grid.cells[top * cols..end * cols].iter().any(|cell| cell.has(LOCKED)) || (top..end).any(taken) {
            return start;
        }
        for x in left..left + width {
            self.canvas.cells[top * cols + x] = self.canvas.cells[start * cols + x];
            for y in top + 1..end {
                self.canvas.cells[y * cols + x] = visible.get(y - top - 1).and_then(|line| line.get(x - left)).copied().unwrap_or_default();
            }
        }
        top
    }

    /// Codex now holds the words itself. Keep the part the paint has not reached yet in gray.
    fn tint(&mut self, speech: &Speech) {
        let Some(composer) = self.composer else { return };
        let cols = self.canvas.cols;
        let (x, y) = self.screen.cursor();
        let mut rest: Vec<Cell> = self.screen.cells(&speech.text).into_iter().filter(|cell| cell.width > 0 && !cell.is(' ')).collect();
        rest.drain(..(rest.len() as f64 * speech.lit) as usize);
        for i in ((composer.start + 1) * cols..y * cols + x).rev() {
            let Some(&last) = rest.last() else { return };
            let cell = &mut self.canvas.cells[i];
            if cell.is(' ') || cell.width == 0 || i % cols < composer.left + INPUT_COLUMN {
                continue;
            }
            if cell.glyph != last.glyph {
                return;
            }
            cell.fg = self.theme.palette.speech;
            rest.pop();
        }
    }

    /// The last answer to your last message, or nothing when it cannot be told apart from the name of a tool.
    pub fn last_answer(&self) -> String {
        let Some(composer) = self.composer else { return String::new() };
        let (left, right) = (composer.left, composer.left + composer.width);
        let row = |y: usize| Line(&self.text[y][left..right]);
        let sent = self.painter.messages.iter().filter(|message| message.0 == left).map(|message| message.3).max().unwrap_or(0);
        let start = (sent..composer.start).rev().find(|&y| row(y).at(0) == '•' && row(y).at(1) == ' ');
        // The name of a tool is bold.
        let Some(start) = start.filter(|&y| !self.screen.grid.row(y)[left + INPUT_COLUMN].has(BOLD | DIM)) else { return String::new() };
        let rows = (start..composer.start).take_while(|&y| y == start || (row(y).starts("  ") && !row(y).is_blank()));
        rows.map(|y| self.screen.text(&self.screen.grid.row(y)[left + INPUT_COLUMN..right])).collect::<Vec<_>>().join(" ")
    }

    /// The answer to your last message as it stands on the screen, line by line.
    pub fn answer_you_see(&self) -> String {
        let Some(composer) = self.composer else { return String::new() };
        let (left, right) = (composer.left, composer.left + composer.width);
        let row = |y: usize| Line(&self.text[y][left..right]);
        let sent = self.painter.messages.iter().filter(|message| message.0 == left).map(|message| message.3 + 1).max().unwrap_or(0);
        let first = self.painter.answer.filter(|&y| y >= sent).unwrap_or(sent);
        let lines = (first..composer.start).take_while(|&y| !row(y).has("Worked for "));
        let text = |y: usize| self.screen.text(&self.screen.grid.row(y)[left + INPUT_COLUMN..right]).trim_end().to_string();
        lines.map(text).collect::<Vec<_>>().join("\n")
    }

    /// The answer to your last message as words to listen to, without code and tables. Of one that is longer than the screen it is the
    /// last part.
    pub fn answer_to_read(&self) -> String {
        let Some(composer) = self.composer else { return String::new() };
        let (left, right) = (composer.left, composer.left + composer.width);
        let row = |y: usize| Line(&self.text[y][left..right]);
        let sent = self.painter.messages.iter().filter(|message| message.0 == left).map(|message| message.3).max().unwrap_or(0);
        let is_dim = |y: usize| self.screen.grid.row(y)[left..right].iter().all(|cell| cell.is(' ') || cell.has(DIM));
        let is_end = |y: usize| row(y).has("Worked for ") && is_dim(y);
        let start = self.painter.answer.filter(|&y| y >= sent);
        // Your message is far above, and so is the start of the answer.
        let is_long = start.is_none() && sent <= 2;
        let Some(first) = start.or_else(|| (sent + 1..composer.start).find(|&y| is_long && row(y).is_blank())) else { return String::new() };
        let mut parts: Vec<String> = vec![String::new()];
        for y in (first..composer.start).take_while(|&y| !is_end(y)) {
            let line = row(y).from(INPUT_COLUMN);
            if y > first && !row(y).slice(0, INPUT_COLUMN).is_blank() {
                break;
            }
            let cells = &self.screen.grid.row(y)[left + INPUT_COLUMN..right];
            let text = self.screen.text(cells);
            let words = text.trim().trim_start_matches(['•', '#', '>', ' ']);
            // Code has its own colors everywhere, and a table has wide gaps.
            let is_plain = cells.iter().any(|cell| cell.fg.is_none() && !cell.is(' ') && cell.width > 0);
            let is_read = is_plain && !text.trim().contains("   ") && words.chars().any(char::is_alphanumeric);
            let is_new = !is_read || line.is_blank() || words.len() < text.trim().len() || line.from(line.spaces()).digits() > 0;
            if is_new {
                parts.push(String::new());
            }
            if is_read && let Some(part) = parts.last_mut() {
                *part += if part.is_empty() { "" } else { " " };
                *part += words;
            }
        }
        parts.retain(|part| !part.is_empty());
        if is_long {
            parts = parts.pop().map(|last| vec!["The full answer is on your screen.".into(), last]).unwrap_or_default();
        }
        // The voice only pauses where a sentence ends.
        parts.iter().map(|part| if part.ends_with(['.', '!', '?', ':']) { part.clone() } else { format!("{part}.") }).collect::<Vec<_>>().join(" ")
    }

    /// The text in the box when that is one row, or nothing.
    fn line(&self) -> Option<String> {
        let Composer { start, mark, end, left, width, focused, cursor_x } = self.composer?;
        let row = &self.screen.grid.row(start + 1)[left..left + width];
        if !focused || mark != start + 1 || end - start != 2 || !row[0].is('›') {
            return None;
        }
        let is_empty = |cell: &Cell| cell.is(' ') || cell.has(DIM) || cell.is_star(row[0].fg);
        let end_of_text = row.iter().rposition(|cell| cell.width > 0 && !is_empty(cell)).map_or(0, |x| x + (row[x].width as usize));
        let shown = end_of_text.max(cursor_x.saturating_sub(left)).clamp(INPUT_COLUMN, width);
        let cells: Vec<Cell> = row[INPUT_COLUMN..shown].iter().map(|cell| if is_empty(cell) && cell.width > 0 { Cell::default() } else { *cell }).collect();
        Some(self.screen.text(&cells))
    }

    /// In Vim's modes the same keys mean something else.
    fn has_mode(&self, modes: &[&str]) -> bool {
        self.composer.is_some_and(|composer| self.text[composer.end + 1..].iter().any(|line| modes.iter().any(|mode| Line(line).has_word(mode))))
    }

    /// What is typed in the box, or nothing when it is not one plain line: menus, files, pictures and long text stay with Codex.
    pub fn typed(&self) -> Option<String> {
        let Composer { start, left, width, .. } = self.composer?;
        let text = self.line()?;
        let is_open = start > 0 && !Line(&self.text[start - 1][left..left + width]).is_blank();
        let native = text.starts_with(['/', '!']) || text.contains(['@', '$', '[']) || self.has_mode(&["NORMAL", "REPLACE"]);
        (!is_open && !native).then_some(text)
    }

    pub fn is_box_empty(&self) -> bool {
        self.line().as_deref() == Some("")
    }

    /// Whether exactly this stands in the box.
    pub fn holds(&self, text: &str) -> bool {
        self.line().is_some_and(|line| line.trim_end() == text)
    }

    /// What the status bar measures, `7d 11% (1d 5h) | RAM 64% free | ctx 12k/872k (1%)`, as names and percent.
    fn gauges(&self) -> Vec<Gauge> {
        let Some(composer) = self.composer else { return Vec::new() };
        let Some(row) = self.text.get(composer.end + 1) else { return Vec::new() };
        let text = Line(&row[composer.left..composer.left + composer.width]).text();
        let gauge = |part: &str| {
            let (before, after) = part.split_once('%')?;
            let from = before.rfind(|ch: char| !ch.is_ascii_digit()).map_or(0, |at| at + 1);
            let name = match part.split_whitespace().next()? {
                "5h" => "5 hours",
                "7d" => "7 days",
                "RAM" => "memory",
                "ctx" => "context",
                other => other,
            };
            Some(Gauge { name: name.into(), percent: before[from..].parse::<u8>().ok()?.min(100), is_free: after.trim() == "free" })
        };
        text.split(" | ").skip(1).filter_map(gauge).collect()
    }

    /// Whether the key for the deck is free: Codex only uses it to delete text behind the cursor.
    pub fn is_deck_free(&self) -> bool {
        self.enabled && self.is_box_empty() && !self.has_mode(&["NORMAL", "REPLACE"])
    }

    /// The command of ours that stands in the box, with the letters to take away.
    pub fn own_command(&self) -> Option<(&'static str, usize)> {
        let text = self.line()?;
        let command = OWN.into_iter().map(|own| own.0).chain([SUIT]).find(|command| text.trim_end() == *command)?;
        let composer = self.composer?;
        let at_end = composer.cursor_x == composer.left + INPUT_COLUMN + text.len();
        // Codex lists only commands it knows. If it ever has this one, it is Codex's.
        let is_ours = !self.text[..composer.start].iter().rev().take(MENU_ROWS).any(|line| Line(line).has(&format!("› {command}")));
        (at_end && is_ours && (self.has_voice || command != TALK) && !self.has_mode(&["NORMAL", "REPLACE"])).then_some((command, text.len()))
    }

    /// What stands behind `/play` in the box. A long path goes over several rows, and nobody knows whether a space was there.
    pub fn asked_video(&self) -> Option<[String; 2]> {
        let Composer { mark, end, left, width, focused, .. } = self.composer?;
        let row = |y: usize| self.screen.text(&self.screen.grid.row(y)[left + INPUT_COLUMN..left + width]).trim_end().to_string();
        let rows: Vec<String> = (mark..end).map(row).collect();
        let is_ours = focused && !self.has_mode(&["NORMAL", "REPLACE"]) && rows[0].strip_prefix(PLAY).is_some_and(|rest| rest.starts_with(' '));
        is_ours.then(|| ["", " "].map(|gap| rows.join(gap)[PLAY.len()..].trim().to_string()))
    }

    /// Whether anything of yours is in the box: text of any length, a command or a picture.
    pub fn has_draft(&self) -> bool {
        let Some(composer) = self.composer.filter(|composer| composer.focused) else { return false };
        let ink = self.screen.grid.row(composer.mark)[composer.left].fg;
        let is_text = |cell: &Cell| !cell.is(' ') && cell.width > 0 && !cell.has(DIM) && !cell.is_star(ink);
        let has_text = |y: usize| self.screen.grid.row(y)[composer.left + INPUT_COLUMN..composer.left + composer.width].iter().any(is_text);
        (composer.mark..composer.end).any(has_text) && !self.has_mode(&["NORMAL", "INSERT", "REPLACE"])
    }

    /// Codex has a voice of its own, `/voice`. While that is on, ours is silent.
    pub fn is_codex_talking(&self) -> bool {
        self.text.iter().rev().take(CODEX_VOICE_ROWS).any(|line| Line(line).has("/voice stop"))
    }

    /// What the talk command does, as soon as you begin to type it.
    fn hint(&self) -> Option<String> {
        let line = self.line().filter(|line| line.starts_with('/'))?;
        match line.trim_end() {
            "/pan" | "/pane" | PANEL => return Some(format!("{PANEL} · hide or show the right side")),
            "/cha" | "/chat" | CHATS => return Some(format!("{CHATS} · your earlier chats, on the left")),
            _ => {}
        }
        if !self.has_voice {
            return None;
        }
        let who = if self.name.is_empty() { "Moonstone" } else { &self.name };
        match line.trim_end() {
            "/t" | "/ta" | "/tal" | TALK => Some(format!("{TALK} · speak with {who}, hands-free")),
            "/vo" | "/voi" | "/voic" | "/voice" => Some(format!("/voice is Codex's own · {TALK} is {who}")),
            _ => None,
        }
    }

    /// Adds the space a spoken phrase needs next to words that are already typed.
    pub fn spaced(&self, text: &str) -> String {
        let (x, y) = self.screen.cursor();
        let row = self.screen.grid.row(y);
        let left = self.composer.map_or(0, |composer| composer.left);
        let is_letter = |cell: &Cell| !cell.is(' ') && !cell.has(DIM) && !cell.is_star(row[left].fg);
        let before = x > left + INPUT_COLUMN && is_letter(&row[x - 1]);
        let after = is_letter(&row[x]);
        format!("{}{text}{}", if before { " " } else { "" }, if after { " " } else { "" })
    }

    /// Sends only the cells that differ from what the terminal already shows.
    /// Tells for each of our pictures whether something below it was drawn, because that can wipe it.
    fn emit(&mut self, areas: &[Area], out: &mut Vec<u8>) -> Vec<bool> {
        let mut touched = vec![false; areas.len()];
        let kept: Vec<Placed> = self.screen.placed.iter().filter(|(id, _)| !self.pictures.hidden.contains(id)).map(|(_, placed)| *placed).collect();
        let Grid { cols, rows, .. } = self.canvas;
        let mut body: Vec<u8> = Vec::new();
        let mut pen = Pen::default();
        let stale = std::mem::take(&mut self.screen.stale);
        // Some terminals keep a mark in every cell a picture has left, until something is written there.
        let mut left: Vec<Placed> = std::mem::take(&mut self.pictures.left);
        left.append(&mut self.screen.vanished);
        let mut wanted = vec![false; cols];
        for y in 0..rows {
            let row = y * cols;
            let mut inside = 0;
            // Columns by which the terminal may have moved what Codex wrote behind a long character.
            let mut moved = 0usize;
            for (x, wanted) in wanted.iter_mut().enumerate() {
                // Drawing below a picture would wipe it.
                if kept.iter().any(|placed| placed.covers(x, y)) {
                    self.canvas.cells[row + x] = self.screen.grid.cells[row + x];
                    (*wanted, inside, moved) = (false, (self.screen.grid.cells[row + x].width as usize).saturating_sub(1), 0);
                    continue;
                }
                let source = self.screen.grid.cells[row + x];
                let is_moved = self.enabled && moved > 0;
                if !self.screen.written[row + x] {
                    moved = moved.saturating_sub(1);
                } else if source.glyph >= LONG {
                    moved += self.screen.reach(source) - source.width as usize;
                }
                *wanted = self.differs(row + x, x, cols, &mut inside) || ((stale || is_moved || left.iter().any(|placed| placed.covers(x, y))) && !source.has(LOCKED));
            }
            for (touched, &(left, _, width, _)) in touched.iter_mut().zip(areas).filter(|(_, area)| (area.1..area.1 + area.3).contains(&y)) {
                let (left, right) = (left.min(cols), cols.min(left + width));
                *touched |= wanted[left..right].contains(&true) || self.screen.written[row + left..row + right].contains(&true);
            }
            let mut x = 0;
            while x < cols {
                let cell = self.canvas.cells[row + x];
                let width = (cell.width as usize).max(1);
                let end = cols.min(x + self.screen.reach(cell));
                let mut next = x + 1;
                if end > x + width {
                    // Some terminals draw the parts of a long character next to each other, over what follows. Blanks go first, so
                    // no part is lost there, and letters go last, so none of them is covered.
                    next = x + width;
                    while next < end && self.canvas.cells[row + next].is(' ') && self.canvas.cells[row + next].width == 1 {
                        next += 1;
                    }
                    if wanted[x..next].contains(&true) {
                        for i in (x + 1..next).chain([x]) {
                            self.draw(&mut body, &mut pen, row + i);
                        }
                        wanted[next..end].fill(true);
                    }
                } else if wanted[x] {
                    self.draw(&mut body, &mut pen, row + x);
                }
                x = next;
            }
        }
        if pen.link != 0 {
            body.extend_from_slice(b"\x1b]8;;\x1b\\");
        }
        std::mem::swap(&mut self.canvas, &mut self.shown);
        self.screen.written.fill(false);
        if !body.is_empty() {
            out.extend_from_slice(b"\x1b7");
            out.append(&mut body);
            out.extend_from_slice(b"\x1b8");
        }
        touched
    }

    /// Settles what belongs in a cell and tells whether the terminal shows something else there.
    /// `inside` counts the columns that still belong to the last wide character.
    fn differs(&mut self, i: usize, x: usize, cols: usize, inside: &mut usize) -> bool {
        let source = self.screen.grid.cells[i];
        // At the right edge there is no room for a character that may be drawn wider than its cell.
        let stays = |k: usize| {
            let source = self.screen.grid.cells[i + k];
            let reach = self.screen.reach(source);
            source.has(LOCKED) || (reach > source.width as usize && x + k + reach > cols)
        };
        if stays(0) {
            self.canvas.cells[i] = source;
        } else if *inside > 0 {
            self.canvas.cells[i] = self.canvas.cells[i - 1].half();
        } else if self.canvas.cells[i].width == 0 && source.width > 0 {
            // The first half is gone.
            self.canvas.cells[i] = Cell::default().bg(self.canvas.cells[i].bg);
        } else if (1..(self.canvas.cells[i].width as usize).min(cols - x)).any(stays) {
            // The second half would be gone.
            self.canvas.cells[i] = Cell::default().bg(self.canvas.cells[i].bg);
        }
        let mut cell = self.canvas.cells[i];
        *inside = if cell.width == 0 { inside.saturating_sub(1) } else { cell.width as usize - 1 };
        let mine = cell != source;
        if mine {
            // Copied from another place it is drawn with a plain underline.
            cell.at &= !LOCKED;
            self.canvas.cells[i] = cell;
        }
        let written = self.screen.written[i..self.canvas.cells.len().min(i + (cell.width as usize).max(1))].contains(&true);
        // Codex leaves old letters behind where a terminal draws such a character narrower than Codex expects. Ours clears them.
        let ragged = self.enabled && written && cell.glyph >= LONG && cell.width > 1;
        let differs = ragged || if mine { written || !self.painted[i] || cell != self.shown.cells[i] } else { self.painted[i] && !written };
        // All columns of a wide character carry its color.
        self.painted[i] = mine || (cell.width == 0 && x > 0 && self.painted[i - 1]);
        differs && !source.has(LOCKED)
    }

    fn draw(&self, body: &mut Vec<u8>, pen: &mut Pen, i: usize) {
        let cell = self.canvas.cells[i];
        if cell.width == 0 || cell.has(LOCKED) {
            return;
        }
        let cols = self.canvas.cols;
        let place = format!("\x1b[{};{}H", i / cols + 1, i % cols + 1);
        if pen.next != Some(i) || i.is_multiple_of(cols) {
            body.extend_from_slice(place.as_bytes());
        }
        if pen.style.is_none_or(|style| !style.same_style(&cell)) {
            cell.style(body);
        }
        if cell.link != pen.link {
            let (params, uri) = self.screen.link(cell.link).map_or(("", ""), |(params, uri)| (params, uri));
            body.extend_from_slice(format!("\x1b]8;{params};{uri}\x1b\\").as_bytes());
        }
        // Terminals disagree about the width of these. Clear their columns first, then none can keep something old.
        if cell.width > 1 {
            body.resize(body.len() + cell.width as usize, b' ');
            body.extend_from_slice(place.as_bytes());
        }
        match self.screen.glyph(cell.glyph) {
            Some(text) => body.extend_from_slice(text.as_bytes()),
            None => body.extend_from_slice(char::from_u32(cell.glyph).unwrap_or(' ').encode_utf8(&mut [0; 4]).as_bytes()),
        }
        // After anything but plain letters and lines, say where to go on. Terminals disagree about the width of symbols.
        let sure = char::from_u32(cell.glyph).is_some_and(|ch| ch.is_ascii() || ch.is_alphabetic() || matches!(ch, '\u{2500}'..='\u{259f}'));
        let next = (cell.width == 1 && sure).then_some(i + 1);
        *pen = Pen { next, style: Some(cell), link: cell.link };
    }
}

#[derive(Default)]
struct Pen {
    next: Option<usize>,
    style: Option<Cell>,
    link: u16,
}

/// Long names of branches end in dots.
fn shortened(text: &str) -> String {
    let text: String = text.chars().filter(|ch| !ch.is_control()).collect();
    if text.chars().count() > LONGEST_FACT { text.chars().take(LONGEST_FACT - 1).chain(['…']).collect() } else { text }
}

/// `2424/2727/2e2e`, as terminals answer it.
fn terminal_color(bytes: &[u8]) -> Option<Color> {
    let end = bytes.iter().position(|byte| !byte.is_ascii_hexdigit() && *byte != b'/')?;
    let text = std::str::from_utf8(&bytes[..end]).ok()?;
    let parts: Vec<u32> = text.split('/').map(|part| u32::from_str_radix(part.get(..2).unwrap_or(part), 16).ok()).collect::<Option<_>>()?;
    let [r, g, b] = parts[..] else { return None };
    Some(Color::rgb(r << 16 | g << 8 | b))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: &[u8] = b"\x1b]11;rgb:2424/2727/2e2e\x1b\\\x1b]10;rgb:ffff/ffff/ffff\x1b\\";
    /// Pieces of real Codex screens, in an order Codex would never use.
    const PIECES: [&str; 53] = [
        "\x1b[?2026h",
        "\x1b[?2026l",
        "\x1b[?25h",
        "\x1b[?25l",
        "\x1b[0m",
        "\x1b[1m",
        "\x1b[2m",
        "\x1b[7m",
        "\x1b[4:3m",
        "\x1b[32m",
        "\x1b[31m",
        "\x1b[48;2;62;64;71m",
        "\x1b[48;2;71;73;79m",
        "\x1b[48;2;99;168;248m",
        "\x1b[48;2;33;58;43m",
        "\x1b[38;2;166;227;161m",
        "\x1b[K",
        "\x1b[2J",
        "\x1b[3L",
        "\x1b[2M",
        "\x1b[2S",
        "\x1b[T",
        "› ",
        "• ",
        "• Edited a.rs (+1 -1)",
        "• Ran ls",
        "• Working (3s • esc to interrupt)",
        "  Worked for 4s • 1:21 PM",
        "  $ rm -rf x",
        "› 1. Yes, proceed (y)",
        "  >_ OpenAI Codex (v1.0)",
        "\x1b[?1049l",
        "\x1b[?1049h",
        "\x1b7",
        "\x1b8",
        "\x1b_Ga=T,t=d,f=100,c=6,r=3,q=2,i=7,m=0,C=1;AAAA\x1b\\",
        "\x1b_Ga=T,t=d,f=100,c=9,r=2,q=2,i=8,m=1,C=1;AAAA\x1b\\\x1b_Gm=0,q=2;BBBB\x1b\\",
        "\x1b_Ga=d,d=i,i=7,q=2;\x1b\\\x1b_Ga=p,i=7,c=6,r=3,C=1,q=2;\x1b\\",
        "\x1b_Ga=d,d=I,i=7,q=2;\x1b\\",
        "\x1b_Ga=d,d=I,i=8,q=2;\x1b\\",
        "    ▸ 4 tool calls · Running ls",
        "$ ls",
        "✓ • 5ms",
        "  └ ",
        "│",
        "   1 +one",
        "🙏",
        "你好",
        "हिन्दी",
        "👩\u{200d}👩\u{200d}👧",
        "\r\n",
        "Would you like to?",
        "                                                                        ",
    ];

    /// A whole screen the way Codex draws it, at work or not.
    fn scene(cols: usize, rows: usize, top: usize, working: bool) -> String {
        let row = |y: usize, text: &str| format!("\x1b[{};1H\x1b[0m\x1b[K{text}", y + 1);
        let work = if working { "\x1b[1m•\x1b[22m Working \x1b[2m(3s • esc to interrupt)" } else { "" };
        let base = rows.saturating_sub(5);
        let blank = " ".repeat(cols);
        let edge = format!("\x1b[48;2;62;64;71m{blank}");
        [
            "\x1b[?2026h\x1b[?25l\x1b[2J".into(),
            row(top, "  \x1b[36m>_ \x1b[39;1mOpenAI Codex\x1b[22;2m (v0.180.0)"),
            row(top + 1, "\x1b[2m     ~/work"),
            row(base.saturating_sub(2), work),
            row(base, &edge),
            row(base + 1, &format!("{edge}\r\x1b[1m›")),
            row(base + 2, &edge),
            row(base + 3, "  \x1b[2m? for shortcuts"),
            format!("\x1b[{};3H\x1b[?25h\x1b[?2026l", base + 2),
        ]
        .concat()
    }

    /// The same screen with a message, short steps of Codex and something it says.
    fn with_turn(scene: &str, cols: usize, y: usize, kind: usize) -> String {
        let bar = format!("\x1b[0;48;2;71;73;79m{}", " ".repeat(cols));
        let row = |y: usize, text: &str| format!("\x1b[{};1H\x1b[0m\x1b[K{text}", y + 1);
        let end = ["  \x1b[2mWorked for 4s", "\x1b[2m▸ Worked for 4s", "", "\x1b[33m■ something else"][kind];
        let rows = [
            row(y, &bar),
            row(y + 1, &format!("{bar}\r› hello")),
            row(y + 2, &bar),
            row(y + 3, ""),
            row(y + 4, "\x1b[32m•\x1b[39m \x1b[1mRan\x1b[22m ls"),
            row(y + 5, "  \x1b[2m└\x1b[22m one हिन्दी"),
            row(y + 6, ""),
            row(y + 7, "\x1b[2m•\x1b[22m onetwo and more"),
            row(y + 8, ""),
            row(y + 9, end),
        ];
        scene.replace("\x1b[?2026l", &format!("\x1b7{}\x1b8\x1b[?2026l", rows.concat()))
    }

    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % sides
        }
    }

    /// Whatever arrives, in any window: nothing breaks, Codex's bytes pass and nothing of ours stays behind.
    #[test]
    fn survives_anything() {
        random_sessions("0..1500", false, false);
    }

    /// The same with steps in full, and with the map and the notes opened and closed on the way.
    #[test]
    fn survives_anything_with_everything_open() {
        random_sessions("0..200", false, true);
        random_sessions("0..60", true, true);
    }

    #[test]
    fn survives_anything_next_to_the_sidebar() {
        random_sessions("0..300", true, false);
    }

    /// More with SEEDS=1500..50000
    fn random_sessions(seeds: &str, is_wide: bool, is_full: bool) {
        let seeds = std::env::var("SEEDS").unwrap_or(seeds.into());
        let (from, to) = seeds.split_once("..").unwrap();
        let (mut drawn, mut full) = (0, 0);
        for seed in from.parse().unwrap()..to.parse().unwrap() {
            let mut dice = Dice(seed);
            let (cols, rows) = if seed % 3 == 0 { (1 + dice.roll(30), 1 + dice.roll(8)) } else { (20 + dice.roll(120), 4 + dice.roll(50)) };
            let (cols, rows) = if is_wide { (130 + cols % 90, 24 + rows) } else { (cols, rows) };
            let mut skin = Skin::new(cols, rows, "");
            // Every third session has sides that somebody has dragged.
            let widths = if seed % 3 == 0 { [28 + seed as usize % 70, 32 + seed as usize % 90, 40 + seed as usize % 120] } else { [0; 3] };
            let sides = |cols, rows, has_board| {
                let right = if has_board { Side::Board } else { Side::Panel };
                sides::share((cols, rows), is_wide && seed % 2 == 1, is_wide.then_some(right), &widths)
            };
            (skin.left, skin.panel) = sides(cols, rows, false);
            if seed % 4 > 0 {
                skin.learn(DARK);
            }
            skin.painter.pictures = seed % 2 == 0;
            skin.painter.hud = seed % 4 == 0;
            skin.pictures.cell = (2.0, 4.0);
            skin.work = if is_full { Work::example(seed as usize) } else { Work::default() };
            let mut codex = b"\x1b[?1049h".to_vec();
            let mut out = Vec::new();
            let mut now = 1_000_000;
            // A second terminal that only sees what leaves this program.
            let (mut mirror, mut seen) = (Screen::new(cols, rows), 0);
            skin.feed(&codex.clone(), now, &mut out);
            let (mut wide, mut tall) = (cols - skin.left - skin.panel, rows);
            for _ in 0..200 {
                now += dice.roll(60) as i64;
                let mut piece = PIECES[dice.roll(PIECES.len())].to_string();
                // Half of the sessions have whole screens and our pictures. There a letter group is never cut in two, as in Codex.
                let whole = seed % 2 == 0 && dice.roll(12) == 0;
                if seed % 2 == 0 && piece.starts_with('ह') {
                    continue;
                }
                if whole {
                    piece = scene(wide, tall, dice.roll(4), dice.roll(3) > 0);
                    if is_full && tall > 18 && wide > 24 {
                        piece = with_turn(&piece, wide, 1 + dice.roll(tall - 17), dice.roll(4));
                    }
                }
                if piece == "\x1b8" && !skin.screen.cursor_saved {
                    continue;
                }
                if is_wide && !whole {
                    // Codex cannot write next to its own columns.
                    piece = format!("\x1b[{};{}H{piece}", 1 + dice.roll(tall), 1 + dice.roll(wide - 60));
                } else if !whole && dice.roll(3) == 0 {
                    piece = format!("\x1b[{};{}H{piece}", 1 + dice.roll(tall + 2), 1 + dice.roll(wide + 2));
                }
                match dice.roll(60) {
                    0 => {
                        (wide, tall) = (1 + dice.roll(90), 1 + dice.roll(40));
                        mirror.feed(&out[seen..]);
                        seen = out.len();
                        if is_wide {
                            (wide, tall) = (wide + 120, tall + 20);
                        }
                        (skin.left, skin.panel) = sides(wide, tall, skin.board.is_on);
                        if skin.is_strange {
                            skin.left = 0;
                        }
                        skin.resize(wide, tall);
                        mirror.resize(wide, tall);
                        wide -= skin.left + skin.panel;
                        // Codex clears the screen after a resize.
                        codex.extend_from_slice(b"\x1b[2J");
                        skin.feed(b"\x1b[2J", now, &mut out);
                    }
                    1 => {
                        skin.speech = Some(Speech {
                            text: "some gray हिन्दी words 你好世界 that 👩\u{200d}💻 are long enough to wrap".into(), wave: Some('▃'), ..Speech::default()
                        })
                    }
                    2 => skin.speech = Some(Speech { text: "words".into(), lit: 0.5, sent: Some((1, 1, None)), ..Speech::default() }),
                    3 => skin.speech = None,
                    5 => skin.notice(b"x", now),
                    6 | 12..=20 if is_full => {
                        drop(skin.work.handle(format!("\x1b[<{};{};{}M", [0, 35, 64, 64, 65][dice.roll(5)], 1 + dice.roll(99), 1 + dice.roll(40)).as_bytes(), true))
                    }
                    7 if is_full => skin.work.turn_around(),
                    21 if is_wide => {
                        // The board has another width than the right side, as in the app.
                        if skin.board.is_on { skin.board.close() } else { skin.board.open() }
                    }
                    27 if is_wide => skin.edge = [None, Some(Side::Chats), Some(Side::Board)][dice.roll(3)],
                    22..=26 if is_wide => drop(skin.board.click((skin.screen.grid.cols - dice.roll(56), dice.roll(40)), now)),
                    8 if is_full => skin.map = Map::example(1 + seed as usize % 90),
                    28..=33 if is_full && skin.map.is_open() => {
                        let press = ["\t", "\r", "\x1b[B", "f", "\x7f"][dice.roll(5)].to_string();
                        let click = format!("\x1b[<{};{};{}M", [0, 35, 65][dice.roll(3)], 1 + dice.roll(200), 1 + dice.roll(50));
                        drop(skin.map.handle(if dice.roll(2) == 0 { press } else { click }.as_bytes(), now));
                    }
                    9 if is_full => skin.notes.show_blank(),
                    10 if is_full => drop((skin.map.handle(b"\x1b", now), skin.notes.handle(b"\x1b", now))),
                    11 if is_full => skin.come_back(),
                    4 => skin.note = Some("listening".into()),
                    _ => {}
                }
                let bytes = piece.as_bytes();
                let cut = dice.roll(bytes.len() + 1);
                for part in [&bytes[..cut], &bytes[cut..]] {
                    skin.feed(part, now, &mut out);
                }
                // Where Codex clears a line, only its own columns are cleared.
                codex.extend_from_slice(if skin.panel > 0 { piece.replace("\x1b[K", "") } else { piece.clone() }.as_bytes());
                if skin.is_strange && skin.left > 0 {
                    wide += std::mem::take(&mut skin.left);
                }
                skin.repaint(now, &mut out);
                skin.typed();
                assert!(skin.enabled, "seed {seed}: the look broke at {wide}x{tall} on {piece:?}");
                mirror.feed(&out[seen..]);
                seen = out.len();
                // A terminal forgets the pictures of a screen that it leaves.
                if !mirror.alternate {
                    mirror.placed.retain(|id, _| !crate::stage::IDS.contains(id));
                }
                let settled = skin.screen.alternate && !skin.screen.in_frame && !skin.screen.cursor_saved && skin.screen.at_rest() && !skin.is_holding();
                if settled && let Some(i) = first_difference(&skin, &mirror) {
                    panic!(
                        "seed {seed}: {wide}x{tall} cell {},{} is {:?} but should be {:?} after {piece:?}",
                        i % mirror.grid.cols,
                        i / mirror.grid.cols,
                        mirror.grid.cells[i],
                        skin.shown.cells[i]
                    );
                }
                if settled {
                    let ours = |id: &u32| mirror.placed.get(id).map(|placed| (placed.x, placed.y, placed.cols, placed.rows));
                    assert_eq!(crate::stage::IDS.each_ref().map(ours), skin.stage.areas(), "seed {seed}: pictures at {wide}x{tall} after {piece:?}");
                    drawn += skin.stage.areas().iter().flatten().count();
                    full += usize::from(skin.work.is_shown());
                }
            }
            skin.flush(now, &mut out);
            // Take our paint out again: what is left must be exactly what Codex sent.
            let is_moved = is_wide && seed % 2 == 1;
            assert!(is_moved || contains_in_order(&out, &codex), "seed {seed}: bytes of Codex were lost");
        }
        assert!(drawn > 100 && (!is_full || full > 100), "our pictures were hardly ever there: {drawn}, and the steps: {full}");
    }

    fn first_difference(skin: &Skin, mirror: &Screen) -> Option<usize> {
        let text = |screen: &Screen, cell: Cell| screen.glyph(cell.glyph).map_or_else(|| char::from_u32(cell.glyph).unwrap().to_string(), str::to_string);
        (0..skin.shown.cells.len()).find(|&i| {
            // What is below a picture cannot be seen. It is drawn again when the picture goes.
            if skin.screen.placed.values().any(|placed| placed.covers(i % skin.shown.cols, i / skin.shown.cols)) {
                return false;
            }
            let (is, should) = (mirror.grid.cells[i], skin.shown.cells[i]);
            is.width != should.width || (is.width > 0 && !is.same_style(&should)) || text(mirror, is) != text(&skin.screen, should)
        })
    }

    fn contains_in_order(out: &[u8], codex: &[u8]) -> bool {
        let mut rest = out.iter();
        codex.iter().all(|byte| rest.any(|other| other == byte))
    }

    /// Paints rows the way Codex sends them, each with its row number, and returns the text and cells that come out.
    fn paint(cols: usize, rows: usize, lines: &[(usize, &str)]) -> (Skin, Vec<String>) {
        let mut skin = Skin::new(cols, rows, "");
        skin.painter.motion.still = true;
        skin.learn(DARK);
        let body: String = lines.iter().map(|(y, line)| format!("\x1b[{};1H\x1b[0m{line}", y + 1)).collect();
        skin.feed(format!("\x1b[?1049h\x1b[?2026h{body}\x1b[?2026l").as_bytes(), 1_000_000, &mut Vec::new());
        let text = (0..rows).map(|y| skin.shown.row(y).iter().map(Cell::column).collect::<String>().trim_end().to_string()).collect();
        (skin, text)
    }

    const CODE: &str = "\x1b[38;2;166;227;161m";
    const BOX: &str = "\x1b[48;2;62;64;71m";

    #[test]
    fn code_is_not_prose() {
        let (skin, text) = paint(60, 6, &[(0, &format!("  {CODE}> db.users.find()")), (2, &format!("  {CODE}# rm -rf build"))]);
        assert_eq!(text[0], "  > db.users.find()");
        assert_eq!(text[2], "  # rm -rf build");
        assert_eq!(skin.shown.row(2)[2].fg, Color::rgb(0xa6e3a1));
        let (_, text) = paint(60, 6, &[(0, &format!("{CODE}  > a quote"))]);
        assert_eq!(text[0], "  ▎ a quote");
    }

    #[test]
    fn dots_in_commands_stay() {
        let (_, text) = paint(
            70,
            6,
            &[
                (0, "\x1b[31m✗ \x1b[0mYou did not approve codex to run printf '• done'"),
                (1, "\x1b[32m✓\x1b[0m built in 1.20s • 4 modules"),
                (2, "\x1b[1;32m✓\x1b[0;2m • 12ms"),
                (3, "\x1b[1;31m✗\x1b[0m (12)\x1b[2m • 5ms"),
            ],
        );
        assert_eq!(text[0], "✗ You did not approve codex to run printf '• done'");
        assert_eq!(text[1], "✓ built in 1.20s • 4 modules");
        assert_eq!(text[2], "✓ · 12ms");
        assert_eq!(text[3], "✗ (12) · 5ms");
    }

    #[test]
    fn thoughts_stay_as_they_are() {
        let boxed = format!("{BOX}{}", " ".repeat(60));
        let prompt = format!("{BOX}› {}", " ".repeat(58));
        let input = [(6, &*boxed), (7, &*prompt), (8, &*boxed)];
        let (_, text) = paint(60, 10, &[&[(0, "  \x1b[2;3mWorked for 3s"), (1, "\x1b[2m• \x1b[2;3mWaited for it (30s)")][..], &input].concat());
        assert_eq!(text[0], "  Worked for 3s");
        assert_eq!(text[1], "● Waited for it (30s)");
        let (_, text) = paint(60, 10, &[&[(0, "\x1b[2m  Worked for 3s"), (1, "\x1b[1m• \x1b[0mWaited \x1b[2m(30s)")][..], &input].concat());
        assert!(text[0].starts_with("☾ ") && text[0].ends_with(" for 3s"), "{}", text[0]);
        assert!(!text[1].starts_with(['●', '•']), "{}", text[1]);
    }

    /// The dashes show where the command ends. They must never cut through it.
    #[test]
    fn a_list_inside_a_command() {
        let row = |text: &str| format!("{BOX}{text}{}", " ".repeat(60 - text.len()));
        let lines = [
            "",
            "  Would you like to run this command?",
            "",
            "  $ cat > PLAN.md <<'EOF'",
            "  # Plan",
            "",
            "  1. Delete the old data",
            "  2. rm -rf ./data",
            "  EOF",
            "",
            "  1. Yes, proceed (y)",
            "  2. No (esc)",
            "",
        ];
        let rows: Vec<String> = lines.iter().map(|line| row(line)).collect();
        // The color of the box is learned from the input box, like in a real session.
        let prompt = format!("{BOX}› {}", " ".repeat(58));
        let mut skin = Skin::new(60, 16, "");
        skin.painter.motion.still = true;
        skin.learn(DARK);
        let screen = |rows: &[String], first: usize| rows.iter().enumerate().map(|(y, row)| format!("\x1b[{};1H\x1b[0m{row}", first + y)).collect::<String>();
        let boxed = [row(""), prompt, row("")];
        skin.feed(format!("\x1b[?1049h\x1b[?2026h{}\x1b[14;3H\x1b[?25h\x1b[?2026l", screen(&boxed, 13)).as_bytes(), 1_000_000, &mut Vec::new());
        assert!(skin.composer.is_some());
        skin.feed(format!("\x1b[?2026h\x1b[2J{}\x1b[?25l\x1b[?2026l", screen(&rows, 2)).as_bytes(), 1_000_100, &mut Vec::new());
        let text: Vec<String> = (0..16).map(|y| skin.shown.row(y).iter().map(Cell::column).collect::<String>().trim_end().to_string()).collect();
        let dashed: Vec<usize> = (0..16).filter(|&y| text[y].starts_with('╌')).collect();
        assert_eq!(dashed, [3, 10], "{text:#?}");
    }

    #[test]
    fn any_folder_name() {
        for (folder, end) in [("/Users/me/café/नमस्ते", "नमस्ते"), ("/Users/me/项目/网站", "网站"), ("/a/long/path/that/does/not/fit/in/the/window/project", "/window/project")]
        {
            let (skin, _) = paint(60, 6, &[(0, "  \x1b[36m>_ \x1b[1mOpenAI Codex\x1b[0;2m (v1.0)"), (1, &format!("\x1b[2m     {folder}"))]);
            let row: String = skin
                .shown
                .row(2)
                .iter()
                .filter(|cell| cell.width > 0)
                .map(|cell| skin.screen.glyph(cell.glyph).map_or_else(|| cell.column().to_string(), str::to_string))
                .collect();
            assert!(row.trim_end().ends_with(end), "{row}");
        }
    }

    #[test]
    fn tools_keep_their_colors() {
        let (skin, _) = paint(60, 6, &[(0, "    \x1b[2;33m▸ Running script 12"), (2, "\x1b[2m  └ first"), (3, "\x1b[2m    ▸ 12 warnings"), (5, "    \x1b[2m▸ 3 tool calls")]);
        assert_eq!(skin.shown.row(0)[4], skin.screen.grid.row(0)[4]);
        assert_eq!(skin.shown.row(3)[4], skin.screen.grid.row(3)[4]);
        assert!(skin.shown.row(5)[6].has(BOLD));
    }

    /// Codex gives every one of these two columns and says where to go on. So must every redraw.
    #[test]
    fn long_emoji_stay_whole() {
        let mut skin = Skin::new(40, 4, "");
        skin.learn(DARK);
        for (x, emoji) in ["⚠\u{fe0f}", "👩\u{200d}💻", "1\u{fe0f}\u{20e3}", "🇮🇳", "👍🏽"].iter().enumerate() {
            skin.feed(format!("\x1b[?1049h\x1b[{};1H\x1b[2m• \x1b[0m{emoji}\x1b[{};5H ok", x % 4 + 1, x % 4 + 1).as_bytes(), 0, &mut Vec::new());
            let row = skin.screen.grid.row(x % 4);
            assert_eq!((row[2].width, row[3].width, row[5].column()), (2, 0, 'o'), "{emoji}");
            assert_eq!(skin.screen.glyph(row[2].glyph), Some(*emoji));
        }
    }

    /// Codex gives the end of हिन्दी three columns, and what was below them stays in none of them.
    #[test]
    fn drafts_in_any_script() {
        for draft in ["हिन्दी", "你好 world", "👩\u{200d}💻 ok", "é e\u{301}", "plain  text"] {
            let line = |text: &str| format!("{BOX}{}\x1b[{{}};1H{BOX}{text}", " ".repeat(60));
            let mut skin = Skin::new(60, 10, "");
            skin.learn(DARK);
            let rows: String = ["", "› \x1b[2mAsk Codex to do anything", ""]
                .iter()
                .enumerate()
                .map(|(y, text)| format!("\x1b[{};1H{}", y + 5, line(text).replace("{}", &(y + 5).to_string())))
                .collect();
            skin.feed(format!("\x1b[?1049h\x1b[?2026h{rows}\x1b[6;3H\x1b[?25h\x1b[?2026l").as_bytes(), 0, &mut Vec::new());
            assert_eq!(skin.typed().as_deref(), Some(""));
            let mut typed = format!("\x1b[?2026h\x1b[6;3H\x1b[0m{BOX}");
            let mut x = 3;
            for cell in skin.screen.cells(draft) {
                let start = x;
                x += usize::from(cell.width > 0) * cell.width as usize;
                if cell.width > 0 {
                    typed += &format!("\x1b[6;{start}H{}", skin.screen.text(&[cell]));
                }
            }
            typed += &format!("\x1b[6;{x}H{}\x1b[6;{x}H\x1b[?2026l", " ".repeat(61 - x));
            skin.feed(typed.as_bytes(), 0, &mut Vec::new());
            assert_eq!(skin.typed().as_deref(), Some(draft));
            assert_eq!(skin.screen.text(&skin.shown.row(5)[2..]).trim_end(), draft);
        }
    }

    /// An input box with one attached picture, the way Codex draws it.
    fn with_picture(file: &std::path::Path) -> (Skin, Vec<u8>) {
        let (cols, rows) = (80, 24);
        let mut skin = Skin::new(cols, rows, "");
        skin.painter.motion.still = true;
        skin.learn(DARK);
        skin.pictures.pasted(vec![file.into()], 1_000_000);
        let boxed = |y: usize, text: &str| format!("\x1b[{y};1H\x1b[0m{BOX}{}\x1b[{y};1H{text}", " ".repeat(80));
        let lines = ["", "", "", "", "", "› \x1b[36m[Image #1]\x1b[39m fix it", ""];
        let body: String = lines.iter().enumerate().map(|(i, line)| boxed(16 + i, line)).collect();
        let picture = "\x1b7\x1b[17;3H\x1b_Ga=T,t=d,f=100,c=6,r=3,q=2,i=49408,m=0,C=1;AAAA\x1b\\\x1b8";
        let mut out = Vec::new();
        skin.feed(format!("\x1b[?1049h\x1b[?1000h\x1b[?2026h{body}{picture}\x1b[21;20H\x1b[?25h\x1b[?2026l").as_bytes(), 1_000_000, &mut out);
        (skin, out)
    }

    fn row(skin: &Skin, y: usize) -> String {
        skin.shown.row(y).iter().map(Cell::column).collect::<String>().trim_end().to_string()
    }

    #[test]
    fn attached_pictures() {
        let file = std::env::temp_dir().join(format!("moonstone view {}.png", std::process::id()));
        // One dark dot.
        let dot = [137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 1, 144, 0, 0, 0, 200, 8, 2, 0, 0, 0];
        std::fs::write(&file, dot).unwrap();
        let (mut skin, mut out) = with_picture(&file);
        // The box keeps its look, and every thumbnail has a cross and a link.
        assert!(row(&skin, 15).starts_with("────") && row(&skin, 21).starts_with("────"));
        assert_eq!((row(&skin, 16).as_str(), row(&skin, 19).as_str()), ("        ×", "   view"));
        assert!(row(&skin, 20).starts_with("❯ [Image #1] fix it"));
        // Nothing is drawn where the picture is, because that would wipe it.
        let mut mirror = Screen::new(80, 24);
        mirror.feed(&out);
        assert_eq!(mirror.placed.len(), 1);
        out.clear();
        let click = |x: usize, y: usize| format!("\x1b[<0;{};{}M\x1b[<0;{};{}m", x + 1, y + 1, x + 1, y + 1).into_bytes();
        // Other clicks and keys go through.
        assert_eq!(skin.pictures.handle(&click(40, 5), 1_000_100).0, click(40, 5));
        assert_eq!(skin.pictures.handle(b"abc", 1_000_100).0, b"abc");
        // A click opens it, Esc closes it, and Codex hears of neither.
        assert_eq!(skin.pictures.handle(&click(4, 17), 1_000_200), (Vec::new(), true));
        for step in 0..200 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            skin.repaint(1_000_300 + step * 30, &mut out);
            if row(&skin, 0).contains(".png") || (0..24).any(|y| row(&skin, y).contains("esc close")) {
                break;
            }
        }
        assert!((0..24).any(|y| row(&skin, y).contains("moonstone view")), "{:#?}", (0..24).map(|y| row(&skin, y)).collect::<Vec<_>>());
        assert!((0..24).any(|y| row(&skin, y).contains("400 × 200")) && out.windows(10).any(|part| part == b"i=18360195"));
        assert_eq!(skin.pictures.handle(b"\x1b", 1_010_000), (Vec::new(), true));
        skin.repaint(1_010_100, &mut out);
        assert!(!(0..24).any(|y| row(&skin, y).contains("esc close")));
        assert!(row(&skin, 20).starts_with("❯ [Image #1] fix it"));
        // A question from Codex always comes to the front.
        skin.pictures.handle(&click(4, 17), 1_020_000);
        skin.feed(b"\x1b[?2026h\x1b[2J\x1b[?25l\x1b[3;3HWould you like to run this?\x1b[?2026l", 1_020_100, &mut out);
        assert!(!skin.pictures.is_open());
        // The cross clicks in front of the mark, presses Delete and goes back.
        let (mut skin, _) = with_picture(&file);
        let sent = skin.pictures.handle(&click(8, 16), 2_000_000).0;
        assert_eq!(String::from_utf8_lossy(&sent).replace('\x1b', "^"), "^[<0;3;21M^[<0;3;21m^[3~^[<0;10;21M^[<0;10;21m");
        assert!(skin.pictures.handle(&click(8, 16), 2_000_100).0.is_empty(), "a double click removes one");
        std::fs::remove_file(file).unwrap();
    }

    /// Light turns to dark and back while Codex keeps drawing for the colors it started with.
    #[test]
    fn codex_stands_behind_the_left_side() {
        let mut skin = Skin::new(200, 40, "auto");
        (skin.left, skin.panel) = (36, 40);
        let mut out = Vec::new();
        skin.feed(b"\x1b[1;1H\x1b[?1049h\x1b[5;11Habc\x1b[K\x1b[H\x1b[1mx\x1b[7;1", 1, &mut out);
        // A place that is cut in two waits for its other half.
        skin.flush(2, &mut out);
        skin.feed(b"49Hz\x1b", 3, &mut out);
        skin.feed(b"[2J\x1b[6n", 4, &mut out);
        assert_eq!(String::from_utf8(out).unwrap(), "\x1b[1;1H\x1b[?1049h\x1b[5;47Habc\x1b[111X\x1b[1;37H\x1b[1mx\x1b[7;185Hz\x1b[2J\x1b[6n");
        assert!(!skin.is_strange && skin.screen.places == 1);
        // What Codex has never used in its own screen would land at the wrong place.
        for new in [&b"\x1b[5G"[..], b"\x1b[2;9r", b"\x1b[3P", b"\x1b[2E", b"\x1b[4D", b"\x1bM", b"\t", b"\r"] {
            skin.is_strange = false;
            skin.feed(new, 5, &mut Vec::new());
            assert!(skin.is_strange, "{new:?}");
        }
        // A title may hold anything.
        skin.is_strange = false;
        skin.feed(b"\x1b]0;a\tb\x07\x1b[?25h\x1b[>1u", 5, &mut Vec::new());
        assert!(!skin.is_strange);
        // Outside its own screen, and in an editor, nothing is moved.
        let mut out = Vec::new();
        skin.feed(b"\x1b]7501;state=clear\x1b\\\x1b[3;1H\r\x1b[?1049l\x1b[3;1H\x1b[K\r\n", 6, &mut out);
        assert!(!skin.is_strange && String::from_utf8(out).unwrap().ends_with("\x1b[3;1H\r\x1b[?1049l\x1b[3;1H\x1b[K\r\n"));
    }

    #[test]
    fn where_a_new_chat_runs_is_only_news_when_it_is_not_here() {
        let line = |name: &str| at_work(&[(23, &format!("  {name}  \x1b[1m⌃x b\x1b[22m \x1b[2mcycle"))], false).shown.row(23)[..20].iter().map(Cell::column).collect::<String>();
        assert_eq!(line("Local").trim(), "");
        assert_eq!(line("Cloud").trim(), "Cloud  ⌃x b cycle");
        // The same words in an answer are not Codex's.
        let answer = at_work(&[(23, "  Local  ⌃x b cycle")], false);
        assert!(answer.shown.row(23)[2].is('L'));
    }

    #[test]
    fn codex_never_wipes_the_sidebar() {
        let mut skin = Skin::new(200, 40, "auto");
        skin.panel = 50;
        let mut out = Vec::new();
        skin.feed(b"\x1b[?1049h\x1b[5;11Habc\x1b[K\x1b[6;1H\x1b[K\x1b", 1, &mut out);
        // Also when it is cut in two.
        skin.feed(b"[7;149Hx\x1b[", 2, &mut out);
        skin.feed(b"K\x1b[8;151H\x1b[Kz", 3, &mut out);
        assert_eq!(String::from_utf8(out).unwrap(), "\x1b[?1049h\x1b[5;11Habc\x1b[137X\x1b[6;1H\x1b[150X\x1b[7;149Hx\x1b[1X\x1b[8;151Hz");
        // Outside its own screen every byte is Codex's.
        let mut out = Vec::new();
        skin.feed(b"\x1b[?1049l\x1b[3;170H\x1b[K", 4, &mut out);
        assert_eq!(out, b"\x1b[?1049l\x1b[3;170H\x1b[K");
        // Without a right side nothing changes.
        skin.panel = 0;
        let mut out = Vec::new();
        skin.feed(b"abc\x1b[K", 4, &mut out);
        assert_eq!(out, b"abc\x1b[K");
    }

    #[test]
    fn follows_the_background() {
        let light = b"\x1b]11;rgb:ffff/ffff/ffff\x1b\\\x1b]10;rgb:1414/1414/1414\x1b\\";
        let screen = format!("\x1b[?1049h\x1b[?2026h\x1b[1;1H\x1b[48;2;33;58;43m{}\x1b[0m\x1b[2;1H• \x1b[38;2;205;214;244mcode\x1b[0m\x1b[?2026l", " ".repeat(60));
        let mut skin = Skin::new(60, 6, "");
        skin.learn(DARK);
        skin.feed(screen.as_bytes(), 0, &mut Vec::new());
        let code = |skin: &Skin| skin.shown.row(1)[2].fg;
        assert!(!skin.theme.is_turned() && code(&skin).is_light());
        for answer in keys::parts(light) {
            assert!(!skin.color(answer), "Codex did not ask, so it must not hear it");
        }
        skin.repaint(100, &mut Vec::new());
        assert!(skin.theme.is_turned() && !code(&skin).is_light());
        assert!(skin.shown.row(0)[5].bg.is_light());
        for answer in keys::parts(DARK) {
            skin.color(answer);
        }
        skin.repaint(200, &mut Vec::new());
        assert!(!skin.theme.is_turned() && code(&skin).is_light());
    }

    /// A session at work with our pictures, and the text of more rows in the chat.
    fn at_work(chat: &[(usize, &str)], working: bool) -> Skin {
        let mut skin = Skin::new(80, 30, "");
        skin.learn(DARK);
        skin.painter.pictures = true;
        skin.pictures.cell = (2.0, 4.0);
        let rows: String = chat.iter().map(|(y, text)| format!("\x1b[{};1H\x1b[0m{text}", y + 1)).collect();
        let screen = scene(80, 30, 1, working).replace("\x1b[?2026l", &format!("{rows}\x1b[27;3H\x1b[?2026l"));
        for time in [1_000_000, 1_002_000] {
            skin.feed(format!("\x1b[?1049h{screen}").as_bytes(), time, &mut Vec::new());
        }
        skin
    }

    fn count(out: &[u8], what: &str) -> usize {
        String::from_utf8_lossy(out).matches(what).count()
    }

    #[test]
    fn pictures_go_when_something_breaks() {
        let mut skin = at_work(&[], true);
        assert!(skin.stage.areas()[..2].iter().all(Option::is_some));
        (skin.lost, skin.enabled) = (true, false);
        let mut out = Vec::new();
        skin.repaint(1_002_050, &mut out);
        assert!(out.is_empty(), "nobody knows whether Codex is in the middle of something");
        skin.feed(b"\x1b[?2026h\x1b[?2026l", 1_002_100, &mut out);
        assert_eq!((count(&out, "a=d,d=I"), skin.stage.areas()), (stage::ACTORS, [None; stage::ACTORS]));
    }

    #[test]
    fn pictures_never_cover_spoken_words() {
        let mut skin = at_work(&[], true);
        skin.speech = Some(Speech { text: "many spoken words ".repeat(12), wave: Some('▃'), ..Speech::default() });
        skin.repaint(1_002_033, &mut Vec::new());
        assert!(skin.stage.areas()[0].is_some() && skin.stage.areas()[1].is_none(), "{:?}", skin.stage.areas());
        skin.speech = Some(Speech { text: "many spoken words ".repeat(110), wave: Some('▃'), ..Speech::default() });
        skin.repaint(1_002_066, &mut Vec::new());
        assert_eq!(skin.stage.areas(), [None; stage::ACTORS]);
    }

    #[test]
    fn a_turn_ends_when_the_title_says_so() {
        // Loading at the start has a spinner as well. It is not a turn.
        let mut skin = at_work(&[], false);
        let mut show = |title: &str, working: bool, time: i64| {
            skin.feed(format!("\x1b]0;{title}\x07{}", scene(80, 30, 1, working)).as_bytes(), time, &mut Vec::new());
            skin.painter.motion.is_busy()
        };
        assert!(!show("⠋ work", false, 1_003_000));
        assert!(show("⠙ fix it | work", true, 1_004_000));
        assert!(show("⠹ fix it | work", false, 1_005_000), "the answer arrives");
        assert!(!show("fix it | work", false, 1_006_000));
    }

    #[test]
    fn a_tool_server_can_ask_too() {
        let form = |title: &str, first: &str| {
            let mut skin = at_work(&[], true);
            let row = |y: usize, text: &str| format!("\x1b[{y};1H{BOX}{}\r{BOX}{text}", " ".repeat(80));
            let view = [row(20, ""), row(21, first), row(22, "  Pick one"), row(23, "  › 1. Allow"), row(24, "    2. Cancel"), row(25, "")].concat();
            skin.feed(format!("{title}\x1b[?2026h\x1b[0m\x1b[20;1H\x1b[J{view}\x1b[?25l\x1b[?2026l").as_bytes(), 1_003_000, &mut Vec::new());
            skin.painter.needs_you
        };
        assert!(form("", "  Field 1/1") && form("\x1b]0;[ ! ] Action Required | work\x07", "  Something new"));
        assert!(!form("\x1b]0;⠋ work\x07", "  Select a model"));
    }

    /// An empty chat in a window of this size, for as long as the reactor needs to start.
    fn new_chat(cols: usize, rows: usize, change: impl Fn(&mut Skin)) -> Skin {
        let mut skin = Skin::new(cols, rows, "");
        skin.learn(DARK);
        (skin.painter.pictures, skin.painter.hud) = (true, true);
        skin.stage.name = "jelly";
        skin.pictures.cell = (2.0, 4.0);
        change(&mut skin);
        skin.feed(format!("\x1b[?1049h{}", scene(cols, rows, 1, false)).as_bytes(), 1_000_000, &mut Vec::new());
        for i in 0..400 {
            if i > 60 && !skin.is_moving(1_000_000 + i * 33) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
            skin.repaint(1_000_000 + i * 33, &mut Vec::new());
        }
        skin
    }

    #[test]
    fn the_reactor_stands_in_an_empty_chat_and_rests() {
        let mut skin = new_chat(160, 50, |_| {});
        let (x, y, cols, rows) = skin.stage.areas()[3].expect("a place for it");
        assert_eq!((x, y, cols, rows), (56, 13, 48, 24));
        let text = |skin: &Skin, y: usize| skin.shown.row(y).iter().map(Cell::column).collect::<String>();
        assert!(text(&skin, y + 6).contains("MODEL") && text(&skin, y + 7).contains("──────•") && text(&skin, y + 15).contains("VOICE"));
        let mut out = Vec::new();
        skin.repaint(1_100_000, &mut out);
        assert!(out.is_empty(), "{} bytes while it rests", out.len());
        // Your first message ends it, and nothing of it stays.
        skin.feed(scene(160, 50, 1, true).replace("\x1b[?2026l", "\x1b[7;1H\x1b[48;2;71;73;79m\x1b[1m› go\x1b[K\x1b[?2026l").as_bytes(), 1_100_100, &mut out);
        assert_eq!(skin.stage.areas()[3], None);
        assert!((10..40).all(|y| text(&skin, y).trim_matches([' ', '│']).is_empty()));
    }

    #[test]
    fn the_reactor_never_covers_anything() {
        let is_there = |skin: Skin| skin.stage.areas()[3].is_some();
        assert!(!is_there(new_chat(160, 26, |_| {})), "too low");
        assert!(!is_there(new_chat(44, 50, |_| {})), "too narrow");
        assert!(!is_there(new_chat(160, 50, |skin| skin.painter.hud = false)));
        assert!(!is_there(new_chat(160, 50, |skin| skin.painter.pictures = false)));
        let mut skin = new_chat(160, 50, |_| {});
        skin.feed(b"\x1b[?2026h\x1b[20;5H\x1b[0mA note from Codex\x1b[45;3H\x1b[?2026l", 1_100_000, &mut Vec::new());
        assert!(skin.stage.areas()[3].is_none() && skin.shown.row(19)[4].is('A'));
    }

    #[test]
    fn a_new_chat_is_one_without_words() {
        // The size of the window, what stands below the header, and what is drawn last.
        let show = |rows: &[(usize, &str)]| {
            let mut skin = new_chat(160, 50, |_| {});
            let text: String = rows.iter().map(|(y, text)| format!("\x1b[{};1H\x1b[0m{text}", y + 1)).collect();
            skin.feed(scene(160, 50, 1, false).replace("\x1b[?2026l", &format!("{text}\x1b[47;3H\x1b[?2026l")).as_bytes(), 1_200_000, &mut Vec::new());
            skin
        };
        let warned = show(&[(4, "\x1b[33m⚠ A tool server did not start"), (5, "  and here is more about it"), (6, "  Tip: write less"), (25, "      ⣀⣤⣶⣿")]);
        assert!(warned.stage.areas()[3].is_some());
        assert!(warned.shown.row(25).iter().all(|cell| cell.is(' ')), "the logo is gone");
        // The model may draw with the same dots.
        let answer = show(&[(4, "\x1b[2m•\x1b[0m The load of today:"), (6, "  ⣀⣤⣶⣿⣿⣶⣤⣀")]);
        assert!(answer.shown.row(6)[2].is('⣀'));
        let drawing = show(&[(4, "\x1b[2m•\x1b[0m The load of today:"), (25, "      ⣀⣤⣶⣿")]);
        assert!(drawing.stage.areas()[3].is_none() && drawing.shown.row(25)[6].is('⣀'));
        // Many tool servers start with the program, and Codex tells about it.
        let starting =
            show(&[(4, "\x1b[1m•\x1b[22m Starting MCP servers (3/10): linear, figma \x1b[2m(2s • esc to interrupt)"), (6, "\x1b[2m•\x1b[0m Conversation reverted to this point.")]);
        assert!(starting.stage.areas()[3].is_some());
    }

    #[test]
    fn pictures_come_back_with_you() {
        let mut skin = new_chat(160, 50, |_| {});
        let sent = |skin: &mut Skin, now: i64| {
            let mut out = Vec::new();
            skin.repaint(now, &mut out);
            [0, 3].map(|actor| count(&out, &format!("a=T,t=d,f=100,i={},", stage::IDS[actor])))
        };
        // It rests, so nothing is sent.
        assert_eq!((sent(&mut skin, 1_300_000), sent(&mut skin, 1_300_100)), ([0, 0], [0, 0]));
        // Orca has built the tab again from its text and tells that you are back.
        skin.come_back();
        assert_eq!((sent(&mut skin, 1_300_200), sent(&mut skin, 1_300_300)), ([1, 1], [0, 0]));
        // Without that signal they come after your next letters, never before them.
        skin.notice(b"a", 1_310_000);
        assert_eq!((sent(&mut skin, 1_310_010), sent(&mut skin, 1_310_500)), ([0, 0], [1, 1]));
    }

    #[test]
    fn pictures_of_codex_come_back_too() {
        let mut skin = new_chat(160, 50, |_| {});
        let mut out = Vec::new();
        skin.feed(b"\x1b[?2026h\x1b[40;5H\x1b_Ga=T,f=100,i=77,c=6,r=3,C=1,q=2;aGk=\x1b\\\x1b[?2026l", 1_300_000, &mut out);
        out.clear();
        skin.repaint(1_300_100, &mut out);
        assert_eq!(count(&out, "i=77"), 0);
        skin.come_back();
        skin.repaint(1_300_200, &mut out);
        assert_eq!((count(&out, "\x1b[40;5H\x1b_Ga=T,f=100,i=77,"), count(&out, "aGk=")), (1, 1));
        // One that Codex has taken away stays away.
        skin.feed(b"\x1b_Ga=d,d=I,i=77,q=2;\x1b\\", 1_300_300, &mut out);
        out.clear();
        skin.come_back();
        skin.repaint(1_300_400, &mut out);
        assert_eq!(count(&out, "i=77"), 0);
    }

    #[test]
    fn pictures_at_rest_take_new_colors() {
        let mut skin = new_chat(160, 50, |_| {});
        let mut out = Vec::new();
        for answer in [&b"\x1b]11;rgb:ffff/ffff/ffff\x1b\\"[..], b"\x1b]10;rgb:1414/1414/1414\x1b\\"] {
            skin.screen.asked = 1;
            skin.color(answer);
        }
        for i in 0..200 {
            std::thread::sleep(std::time::Duration::from_millis(1));
            skin.repaint(1_200_000 + i * 33, &mut out);
        }
        for id in [stage::IDS[0], stage::IDS[3]] {
            assert!(count(&out, &format!("a=T,t=d,f=100,i={id},")) > 0, "{id} kept its old colors");
        }
        out.clear();
        skin.repaint(1_300_000, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn the_reactor_comes_without_motion_too() {
        let skin = new_chat(160, 50, |skin| skin.painter.motion.still = true);
        assert!(skin.stage.areas()[3].is_some() && !skin.is_moving(1_200_000));
    }

    #[test]
    fn a_question_right_after_a_key_opens_its_eyes() {
        let mut skin = at_work(&[], true);
        skin.notice(b"x", 1_002_900);
        let row = |y: usize, text: &str| format!("\x1b[{y};1H{BOX}{}\r{BOX}{text}", " ".repeat(80));
        let view = [row(20, ""), row(21, "  Field 1/1"), row(22, "  Go on?"), row(23, "  › 1. Allow"), row(24, "    2. Cancel"), row(25, "")].concat();
        let mut out = Vec::new();
        skin.feed(format!("\x1b[?2026h\x1b[0m\x1b[20;1H\x1b[J{view}\x1b[?25l\x1b[?2026l").as_bytes(), 1_003_000, &mut out);
        // Codex draws nothing more. Our own frames have to bring the rest.
        let mut time = 1_003_000;
        while skin.is_moving(time) {
            time += 33;
            skin.repaint(time, &mut out);
        }
        let Some(shown) = skin.stage.shown[0] else { panic!("no companion") };
        assert!(matches!(shown.look, stage::Look::Companion(pose) if pose.eyes == crate::sprite::Eyes::Wide), "{shown:?}");
    }

    #[test]
    fn letters_behind_a_long_one_are_put_in_place() {
        // Many terminals give this group two columns where Codex counts one, and the rest of the row moves.
        let mut skin = at_work(&[], false);
        let mut out = Vec::new();
        skin.feed("\x1b[?2026h\x1b[11;3H\x1b[0mநண்பா ab\x1b[?2026l".as_bytes(), 1_003_000, &mut out);
        let all = String::from_utf8_lossy(&out).into_owned();
        let ours = &all[all.find("ab").unwrap() + 2..];
        assert!(ours.contains("ab"), "{ours:?}");
        out.clear();
        skin.repaint(1_003_033, &mut out);
        assert!(out.is_empty(), "once is enough");
    }

    #[test]
    fn a_long_question_is_read_whole() {
        let mut skin = at_work(&[], true);
        let row = |y: usize, text: &str| format!("\x1b[{y};1H{BOX}{}\r{BOX}{text}", " ".repeat(80));
        let view = [
            row(19, ""),
            row(20, "  Question 1/2"),
            row(21, "  Should I delete the old files or"),
            row(22, "  keep them until the release?"),
            row(23, ""),
            row(24, "  › 1. Delete"),
            row(25, ""),
        ]
        .concat();
        skin.feed(format!("\x1b[?2026h\x1b[0m\x1b[19;1H\x1b[J{view}\x1b[?25l\x1b[?2026l").as_bytes(), 1_003_000, &mut Vec::new());
        assert_eq!(skin.painter.question, "Should I delete the old files or keep them until the release?");
    }

    #[test]
    fn the_wave_makes_room_for_text() {
        let wave = wave_at;
        let long = "word ".repeat(23);
        assert_eq!(wave(&[]), Some((82, 23, 36, 2)));
        // Behind the working line, up to the right edge.
        assert_eq!(wave(&[(23, "\x1b[24;101Hwords of Codex")]), Some((82, 24, 36, 1)));
        assert_eq!(wave(&[(24, &long)]), None);
    }

    /// A frame while an answer is written: the title turns, there is no busy line.
    fn writing(rows: &[(usize, &str)]) -> String {
        let body: String = rows.iter().map(|(y, text)| format!("\x1b[{};1H\x1b[0m{text}", y + 1)).collect();
        format!("\x1b]0;\u{280b} work\x07{}", scene(80, 30, 1, false).replace("\x1b[?2026l", &format!("{body}\x1b[27;3H\x1b[?2026l")))
    }

    #[test]
    fn a_half_frame_waits_for_its_other_half() {
        let mut skin = at_work(&[], true);
        let answer = (11, "\x1b[2m•\x1b[0m The header has room.");
        let mut out = Vec::new();
        let mut show = |skin: &mut Skin, rows: &[(usize, &str)], now: i64| {
            out.clear();
            skin.feed(writing(rows).as_bytes(), now, &mut out);
            (out.ends_with(FRAME_END), skin.held_until(now))
        };
        assert_eq!(show(&mut skin, &[answer], 1_003_000), (true, None));
        // The answer is gone for a moment. Codex's bytes pass, only the end of the frame waits.
        assert_eq!(show(&mut skin, &[(11, "  Pad")], 1_003_010), (false, Some(1_003_060)));
        assert_eq!(show(&mut skin, &[answer, (12, "  Padding")], 1_003_020), (true, None));
        // It stays away, so that was no half frame. It is shown as it is, and nothing waits forever.
        assert_eq!(show(&mut skin, &[(11, "  Else")], 1_003_030), (false, Some(1_003_080)));
        let mut late = Vec::new();
        skin.flush(1_003_080, &mut late);
        assert!(late.ends_with(FRAME_END) && !skin.is_holding());
        // You are typing: a letter never waits.
        assert!(show(&mut skin, &[answer], 1_004_000).0);
        skin.notice(b"x", 1_004_005);
        assert!(show(&mut skin, &[(11, "  Pad")], 1_004_010).0);
    }

    #[test]
    fn text_flows_in_and_ends_as_codex_wrote_it() {
        let mut skin = at_work(&[], true);
        let row = |skin: &Skin| skin.shown.row(11).iter().map(Cell::column).collect::<String>().trim_end().to_string();
        let words = "\x1b[2m•\x1b[0m The header has room to breathe now, on every side";
        skin.feed(writing(&[(11, "\x1b[2m•\x1b[0m")]).as_bytes(), 1_003_000, &mut Vec::new());
        skin.feed(writing(&[(11, words)]).as_bytes(), 1_003_100, &mut Vec::new());
        skin.repaint(1_003_166, &mut Vec::new());
        let early = row(&skin);
        assert!(early.contains('●') && early.contains("The") && !early.contains("every"), "{early}");
        skin.repaint(1_003_700, &mut Vec::new());
        assert_eq!(row(&skin).trim_start(), "The header has room to breathe now, on every side");
        // Long lumps are not later than a fifth of a second.
        let long = format!("\x1b[2m•\x1b[0m {}", "word ".repeat(15));
        skin.feed(writing(&[(11, words), (13, &long), (14, &"  word ".repeat(11)), (15, &"  word ".repeat(11))]).as_bytes(), 1_004_000, &mut Vec::new());
        skin.repaint(1_004_000 + 200 + 33, &mut Vec::new());
        assert!((0..75).all(|x| skin.painter.motion.age(15, x) >= 0.0));
    }

    #[test]
    fn a_track_ties_the_steps_together() {
        let edge = format!("\x1b[48;2;71;73;79m{}", " ".repeat(80));
        let sent = format!("{edge}\r\x1b[1m›\x1b[22m go on");
        let tool = "\x1b[32m•\x1b[0m \x1b[1mRan\x1b[0m ls";
        let rows =
            [(3, edge.as_str()), (4, sent.as_str()), (5, edge.as_str()), (7, tool), (8, "\x1b[2m  └ one"), (10, "\x1b[2m•\x1b[0m Done."), (12, "\x1b[2m  Worked for 3s • 1:21 PM")];
        let column = |skin: &Skin| (4..16).map(|y| skin.shown.row(y)[0].column()).collect::<String>();
        let mut skin = at_work(&rows, false);
        skin.painter.hud = true;
        skin.repaint(1_009_000, &mut Vec::new());
        // Your message, the step, the answer with the face over it, and the end.
        assert_eq!(column(&skin), "❯ │●││ │☾   ");
        skin.painter.hud = false;
        skin.repaint(1_010_000, &mut Vec::new());
        assert_eq!(column(&skin), "❯  ●    ☾   ");
    }

    #[test]
    fn its_face_thinks_and_answers() {
        let face = |chat: &[(usize, &str)], working: bool| at_work(chat, working).stage.areas()[1];
        // On the busy line first, then where the last answer starts.
        assert_eq!(face(&[], true), Some((0, 23, 2, 1)));
        let answer = (11, "\x1b[2m•\x1b[0m The new one.");
        assert_eq!(face(&[answer], true), Some((0, 23, 2, 1)));
        assert_eq!(face(&[answer], false), Some((0, 11, 2, 1)));
        // Not next to a thought or a tool.
        assert_eq!(face(&[(11, "\x1b[2m• \x1b[3mA thought")], false), None);
        assert_eq!(face(&[(11, "\x1b[32m•\x1b[0m \x1b[1mRan\x1b[0m ls")], false), None);
        let skin = at_work(&[answer], false);
        assert_eq!(skin.shown.row(11)[..6].iter().map(Cell::column).collect::<String>(), "  The ");
    }

    /// The list for `/` over a chat that comes right up to it.
    fn menu_rows() -> Vec<(usize, String)> {
        let entry = |name: &str, text: &str| format!("  {name:<10}\x1b[2m{text}");
        let chosen = format!("\x1b[48;2;99;168;248m{:<80}", "› /model    choose a model");
        vec![
            (19, "  /usr/bin  is a folder".into()),
            (20, chosen),
            (21, entry("/fast", "2x speed")),
            (22, entry("/ide", "your editor")),
            (23, entry("/vim", "Vim keys")),
            (24, entry("/keymap", "keys")),
        ]
    }

    #[test]
    fn a_video_leaves_nothing_behind() {
        let mut skin = at_work(&[], false);
        let area = (10, 4, 40, 12);
        skin.player = Player::standing(area);
        let mut mirror = Screen::new(80, 30);
        let mut show = |skin: &mut Skin, now: i64| {
            let mut out = Vec::new();
            skin.repaint(now, &mut out);
            mirror.written.fill(false);
            mirror.feed(&out);
            (String::from_utf8_lossy(&out).into_owned(), mirror.written.clone())
        };
        let (out, _) = show(&mut skin, 1_010_000);
        assert!(out.contains("i=1836019567"), "the last frame is there");
        // Its place, wherever that was in the end.
        let area = skin.player.area().unwrap();
        skin.player.shut();
        let (out, written) = show(&mut skin, 1_010_100);
        assert!(out.contains("a=d,d=I,i=1836019567"));
        // Orca draws a pattern in every cell that is not written again.
        for y in area.1..area.1 + area.3 {
            assert!((area.0..area.0 + area.2).all(|x| written[y * 80 + x]), "row {y} still has the mark of the video");
        }
    }

    #[test]
    fn the_deck_knows_what_the_status_bar_measures() {
        let skin = at_work(&[(28, "  GPT-6.3 Astra | 7d 11% (1d 5h) | RAM 64% free | ctx 0/872k (3%)")], false);
        let known: Vec<_> = skin.gauges().into_iter().map(|gauge| (gauge.name, gauge.percent, gauge.is_free)).collect();
        assert_eq!(known, [("7 days".to_string(), 11, false), ("memory".to_string(), 64, true), ("context".to_string(), 3, false)]);
        assert!(at_work(&[], false).gauges().is_empty());
    }

    #[test]
    fn a_menu_has_its_own_sheet() {
        let rows = menu_rows();
        let rows: Vec<(usize, &str)> = rows.iter().map(|(y, text)| (*y, text.as_str())).collect();
        let skin = at_work(&rows, false);
        let sheet = skin.theme.message.unwrap();
        for y in 21..=24 {
            assert!(skin.shown.row(y).iter().all(|cell| cell.bg == sheet), "row {y}");
        }
        assert!(skin.shown.row(20).iter().all(|cell| cell.bg.is_rgb() && cell.bg != sheet));
        assert!(skin.shown.row(19).iter().all(|cell| cell.bg.is_none()), "the chat is not part of it");
        // While Codex works, the wave leaves when the list opens.
        let working = (18, "\x1b[1m•\x1b[22m Working \x1b[2m(3s • esc to interrupt)");
        assert!(wave_at(&[working, (23, "\x1b[2K")]).is_some());
        assert_eq!(wave_at(&[&[working][..], &rows].concat()), None);
    }

    fn wave_at(chat: &[(usize, &str)]) -> Option<Area> {
        let mut skin = Skin::new(120, 30, "");
        skin.learn(DARK);
        (skin.painter.pictures, skin.painter.hud) = (true, true);
        skin.pictures.cell = (2.0, 4.0);
        let rows: String = chat.iter().map(|(y, text)| format!("\x1b[{};1H\x1b[0m{text}", y + 1)).collect();
        let screen = scene(120, 30, 1, true).replace("\x1b[?2026l", &format!("{rows}\x1b[27;3H\x1b[?2026l"));
        for time in [1_000_000, 1_002_000] {
            skin.feed(format!("\x1b[?1049h{screen}").as_bytes(), time, &mut Vec::new());
        }
        skin.stage.areas()[2]
    }

    #[test]
    fn reads_an_answer_without_code_and_tables() {
        let edge = format!("\x1b[48;2;71;73;79m{}", " ".repeat(80));
        let sent = format!("{edge}\r\x1b[1m›\x1b[22m and now?");
        let answer = [
            (3, edge.as_str()),
            (4, sent.as_str()),
            (5, edge.as_str()),
            (7, "\x1b[2m•\x1b[0m \x1b[1mTwo files\x1b[0m changed, and the"),
            (8, "  tests pass."),
            (10, "\x1b[2C\x1b[38;2;166;227;161mlet x = 1;"),
            (12, "  Name     Size"),
            (13, "  1. Open the page"),
            (14, "  2. Look at it"),
            (16, "\x1b[2m  Worked for 3s • 1:21 PM"),
        ];
        assert_eq!(at_work(&answer, false).answer_to_read(), "Two files changed, and the tests pass. 1. Open the page. 2. Look at it.");
        // Its start is above the screen.
        assert_eq!(
            at_work(&[(3, "  middle of it"), (5, "  All is well now."), (7, "\x1b[2m  Worked for 3s • 1:21 PM")], false).answer_to_read(),
            "The full answer is on your screen. All is well now."
        );
        assert_eq!(at_work(&answer[..3], false).answer_to_read(), "");
    }

    #[test]
    fn knows_a_draft_and_the_talk_command() {
        let mut skin = at_work(&[], false);
        skin.has_voice = true;
        let mut typed = |text: &str, footer: &str| {
            let frame = format!(
                "\x1b[?2026h\x1b[27;3H\x1b[0;48;2;62;64;71m\x1b[K\x1b[27;3H{text}\x1b[s\x1b[0m\x1b[30;1H\x1b[K{footer}\x1b[27;{}H\x1b[?2026l",
                3 + text.chars().filter(|ch| !ch.is_control()).count()
            );
            skin.feed(frame.as_bytes(), 1_010_000, &mut Vec::new());
            (skin.has_draft(), skin.own_command().map(|(_, letters)| letters), skin.is_box_empty())
        };
        assert_eq!(typed("hello @file [x]", ""), (true, None, false));
        assert_eq!(typed("/talk", ""), (true, Some(5), false));
        assert_eq!(typed("/talk ", ""), (true, Some(6), false));
        assert_eq!(typed("/talks", ""), (true, None, false));
        assert_eq!(typed("say /talk", ""), (true, None, false));
        assert_eq!(typed("", ""), (false, None, true));
        assert_eq!(typed("hello", "  INSERT"), (false, None, false));
        // One day Codex may have a command with this name.
        assert_eq!(typed("/talk", "").1, Some(5));
        skin.feed("\x1b[?2026h\x1b[25;1H\x1b[0;48;2;99;168;248m› /talk  its own\x1b[27;8H\x1b[?2026l".as_bytes(), 1_010_000, &mut Vec::new());
        assert_eq!((skin.is_box_empty(), skin.has_draft(), skin.own_command().map(|(_, letters)| letters)), (false, true, None));
    }

    #[test]
    fn a_second_header_gets_blocks_and_costs_nothing() {
        let mut skin = at_work(&[(9, "  \x1b[36m>_ \x1b[39;1mOpenAI Codex\x1b[22;2m (v0.180.0)"), (10, "\x1b[2m     ~/work")], false);
        skin.repaint(1_009_000, &mut Vec::new());
        assert_eq!(skin.stage.areas()[0], Some((1, 0, 12, 4)));
        assert!(skin.shown.row(9).iter().any(|cell| cell.is('▀')), "the second one is there too");
        let mut out = Vec::new();
        skin.repaint(1_010_000, &mut out);
        assert!(out.is_empty(), "{} bytes while nothing moves", out.len());
    }

    #[test]
    fn says_only_the_answer_to_your_last_message() {
        let edge = format!("\x1b[48;2;71;73;79m{}", " ".repeat(80));
        let sent = format!("{edge}\r\x1b[1m›\x1b[22m and now?");
        let old = [(5, "\x1b[2m•\x1b[0m The old answer. More."), (7, edge.as_str()), (8, sent.as_str()), (9, edge.as_str())];
        let answer = |rest: &[(usize, &str)]| at_work(&[&old[..], rest].concat(), false).last_answer().split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(answer(&[(11, "\x1b[2m•\x1b[0m The new one."), (12, "  It goes on.")]), "The new one. It goes on.");
        assert_eq!(answer(&[(11, "\x1b[2m•\x1b[0m \x1b[1mRan\x1b[0m ls")]), "");
        assert_eq!(answer(&[(11, "\x1b[31m■ Conversation interrupted")]), "");
    }

    #[test]
    fn leaves_your_shell_alone() {
        let (plain, _) = paint(60, 8, &[(0, "\x1b[2m•\x1b[0m hello"), (2, "\x1b[2m  Worked for 3s")]);
        for mut skin in [plain, at_work(&[], true)] {
            let mut out = Vec::new();
            skin.feed(b"\x1b[?1049l", 1_002_100, &mut out);
            assert_eq!(out, b"\x1b[?1049l");
            out.clear();
            skin.repaint(1_002_200, &mut out);
            assert!(out.is_empty() && skin.stage.areas() == [None; stage::ACTORS], "{:?}", String::from_utf8_lossy(&out));
        }
    }

    /// The colors and words of a reply, in every style a reply can have, never turn into one of Codex's own labels.
    #[test]
    fn a_question_takes_the_enter_from_our_list() {
        let mut skin = Skin::new(80, 24, "");
        skin.painter.motion.still = true;
        skin.learn(DARK);
        let mut out = Vec::new();
        let edge = format!("\x1b[48;2;62;64;71m{}", " ".repeat(80));
        let row = |y: usize, text: &str| format!("\x1b[{};1H\x1b[0m\x1b[K{text}", y + 1);
        let screen = |text: &str| [row(19, &edge), row(20, &format!("{edge}\r\x1b[1m›\x1b[22m {text}")), row(21, &edge), format!("\x1b[21;{}H\x1b[?25h", 3 + text.len())].concat();
        skin.feed(format!("\x1b[?1049h\x1b[?2026h{}\x1b[?2026l", screen("/ch")).as_bytes(), 1_000_000, &mut out);
        assert_eq!((skin.slash.rows(), skin.composer.is_some()), (2, true));
        let question = [
            row(18, &edge),
            row(19, &format!("{edge}\r  \x1b[1mWould you like to run this?")),
            row(20, &format!("{edge}\r› 1. Yes")),
            row(21, &format!("{edge}\r  enter to confirm")),
        ]
        .concat();
        skin.feed(format!("\x1b[?2026h\x1b[?25l{question}\x1b[?2026l").as_bytes(), 1_000_100, &mut out);
        assert_eq!((skin.slash.rows(), skin.slash.handle(b"\r", skin.frames), skin.composer.is_some()), (0, None, false));
    }

    #[test]
    fn replies_keep_their_words() {
        let replies = [
            "• \x1b[1mRan\x1b[0m the tests",
            "• \x1b[1mEdited\x1b[0m a.md (+1 -1)",
            "  Worked for 4s • 1:21 PM",
            "  Worked for me",
            "• Working (3s • esc to interrupt)",
            "• \x1b[1mViewed image\x1b[0m of it",
            "  >_ OpenAI Codex (v9)",
            "  └ app",
        ];
        for reply in replies {
            let mut skin = Skin::new(80, 10, "");
            skin.learn(DARK);
            let reply = reply.replacen('•', "\x1b[2m•\x1b[0m", usize::from(reply.starts_with('•')));
            let screen = format!("\x1b[?1049h\x1b[?2026h\x1b[3;1H{reply}\x1b[?2026l");
            skin.feed(screen.as_bytes(), 1_000_000, &mut Vec::new());
            let text = |grid: &Grid| grid.row(2).iter().map(Cell::column).collect::<String>().trim_end().replace('•', "●");
            let same = text(&skin.shown) == text(&skin.screen.grid);
            assert!(same, "{} became {}", text(&skin.screen.grid), text(&skin.shown));
        }
    }
}
