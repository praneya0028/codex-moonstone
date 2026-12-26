//! One loop that waits for keys, for Codex, for the microphone and for the next animation frame.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::answers::{Answers, SIGHT};
use crate::avatar::Avatar;
use crate::board;
use crate::chats::{self, Go};
use crate::config::{self, Config};
use crate::deck::{Act, Page};
use crate::persona::{self, Speaker};
use crate::pty::{self, Child, Raw};
use crate::recall::Recall;
use crate::sidebar;
use crate::sides::{self, SIDES, Side};
use crate::skin::{CHATS, CHESS, Door, ELSEWHERE, MAP, NOTES, PANEL, PLAY, STEPS, SUIT, Skin, TALK};
use crate::sound::{News, Sound};
use crate::stage;
use crate::voice::{Room, Voice};
use crate::{keys, launch, map, notes, paste, player, slash};

/// The terminal answers at once, or not at all.
const ANSWER_MS: i64 = 900;
const MOST_ASKED: u32 = 20;
const SETTLE_MS: i64 = 60;
const IDLE_MS: i64 = 60_000;
const FRAME_MS: i64 = 33;
/// Codex hands the screen back right after Ctrl+Z. Later than this it leaves for another reason.
const SUSPEND_MS: i64 = 500;
/// It still sends a few last bytes then. Wait until it is quiet, but not longer than it waits for the shell, which is a second.
const LAST_BYTES_MS: i64 = 40;
const LAST_BYTES_MAX_MS: i64 = 500;
const LEAVE_SCREEN: &[u8] = b"\x1b[?1049l";
const TAKE_SCREEN: &[u8] = b"\x1b[?2004h";
const BATCH: usize = 1 << 18;
const ESC_MS: i64 = 1500;
const SPLIT_MS: i64 = 20;
const ASK_MS: i64 = 1500;
const WAITED_MS: i64 = 1500;
const STOPPED_MS: i64 = 3000;
/// Two clicks on an edge within this time give a side its normal width.
const TWICE_MS: i64 = 400;
const IN_FLIGHT_MS: i64 = 30;
/// F13, as terminals with the newer keyboard protocol send it.
const NO_KEY: &[u8] = b"\x1b[57376u";
/// Ctrl+/, with which Codex goes from the main chat to the side chat and back.
const SWITCH_SIDE: &[u8] = b"\x1b[47;5u";
/// Esc twice, with which Codex goes to your earlier messages.
const GO_BACK: &[u8] = b"\x1b[27u\x1b[27u";
/// One more Esc directly after that is only haste. In the empty box it would start to change an old message.
const HASTE_MS: i64 = 500;
const COMMAND_MS: i64 = 2000;
const REST_MS: i64 = 700;
const MOST_SEEN: usize = 4;
/// Codex keeps a draft that Ctrl+C clears. In an empty box the same key would close it, so there is always a space.
const CLEAR_BOX: &[u8] = b"\x1b[F\x1b[200~ \x1b[201~\x03";
const CLEARED: &str = "cleared · ↑ brings it back";

/// Milliseconds that only ever go forward, also when the clock of the computer is set back.
pub fn now() -> i64 {
    static START: OnceLock<(Instant, i64)> = OnceLock::new();
    let (start, at) = START.get_or_init(|| (Instant::now(), SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64)));
    at + start.elapsed().as_millis() as i64
}

struct App {
    child: Child,
    raw: Raw,
    skin: Skin,
    voice: Voice,
    recall: Recall,
    /// Keys Codex has not taken yet.
    input: Vec<u8>,
    suspend_until: i64,
    suspend_at: Option<i64>,
    left_at: Option<i64>,
    recent: Vec<u8>,
    hold_until: Option<i64>,
    frame_at: Option<i64>,
    ask_twice: bool,
    /// Until when a second Esc stops Codex or clears the box, and which of them it is.
    esc_until: Option<i64>,
    clears: bool,
    cleared_at: i64,
    /// Codex works on your message or asks you something.
    at_work: bool,
    pasting: bool,
    swallows: bool,
    sound: Sound,
    speaker: Speaker,
    greeted: bool,
    /// When you last pressed a key that stops Codex.
    stopped_at: i64,
    wait_for_me: bool,
    waited_at: i64,
    /// False while you are in another window. Unknown until the terminal says so.
    here: Option<bool>,
    /// When the terminal was asked for its colors, and what it says.
    asked_at: i64,
    answers: Answers,
    /// The end of the last read.
    tail: Vec<u8>,
    config: Config,
    helper: Option<PathBuf>,
    /// A command from the deck that Codex has in its box soon, and until when to wait for that.
    command: Option<(String, i64)>,
    rests_until: i64,
    /// The videos you saw last.
    seen: Vec<PathBuf>,
    probe: Probe,
    /// Text that is being pasted into the notes.
    noted: paste::Reader,
    /// You were writing when a question came, so keys are held back until you pause.
    was_writing: bool,
    /// The side whose edge you hold, the width you had chosen for it before, and how many columns beside the edge you took it.
    held: Option<(Side, usize, usize)>,
    /// The edge you took last, and when.
    taken: Option<(Side, i64)>,
    /// A side has one column more than it needs.
    is_nudged: bool,
    /// The columns that Codex has been given, and when.
    given: (usize, i64),
    /// The first column and the width of Codex when it drew last, and how many frames it had finished then.
    drawn: (usize, usize, u64),
}

/// Runs Codex under the look and returns its exit code.
pub fn run(program: &str, args: &[OsString], look: bool, config: &Config, helper: Option<PathBuf>) -> std::io::Result<i32> {
    std::panic::set_hook(Box::new(|_| {}));
    let size = pty::size();
    let signals = pty::signals()?;
    let is_inline = args.iter().any(|arg| arg == "--no-alt-screen");
    let (left, panel) = if look && !is_inline { sides(config, size, false) } else { (0, 0) };
    let child = pty::spawn(program, args, narrow(size, left + panel))?;
    let raw = Raw::new()?;
    let mut skin = Skin::new(size.ws_col as usize, size.ws_row as usize, &config.theme);
    skin.enabled = look;
    (skin.left, skin.panel) = (left, panel);
    skin.pictures.cell = cell_size(size);
    skin.painter.motion.still = !config.is_on("motion");
    skin.painter.zen = config.is_on("zen");
    skin.work.is_on = config.is_on("steps");
    skin.painter.avatar = Some(Avatar::named(&config.avatar));
    skin.stage.name = Avatar::named(&config.avatar).name;
    skin.painter.pictures = look && stage::is_supported();
    skin.painter.hud = config.is_on("hud");
    skin.folder = launch::folder(args);
    skin.chats.folder = skin.folder.to_string_lossy().into();
    skin.chats.keep_in(config::path().map(|file| file.with_file_name("order.json")));
    skin.has_voice = config.is_on("voice") && helper.is_some();
    (skin.name, skin.you) = (config.name.clone(), config.you.clone());
    (skin.deck.theme, skin.deck.avatar, skin.deck.on) = (config.theme.clone(), config.avatar.clone(), config.switches());
    let mut app = App {
        child,
        raw,
        skin,
        voice: Voice::new(helper.clone().filter(|_| config.is_on("voice"))),
        recall: Recall::default(),
        input: Vec::new(),
        suspend_until: 0,
        suspend_at: None,
        left_at: None,
        recent: Vec::new(),
        hold_until: None,
        frame_at: None,
        ask_twice: config.is_on("ask_twice"),
        esc_until: None,
        clears: false,
        cleared_at: 0,
        at_work: false,
        pasting: false,
        swallows: false,
        sound: Sound::new(config.is_on("sound")),
        speaker: Speaker::new(config.is_on("speak"), config.speaker.clone()),
        greeted: false,
        stopped_at: 0,
        wait_for_me: config.is_on("wait_for_me"),
        waited_at: 0,
        here: None,
        asked_at: 0,
        answers: Answers::default(),
        tail: Vec::new(),
        config: config.clone(),
        helper,
        command: None,
        rests_until: 0,
        seen: Vec::new(),
        probe: Probe::default(),
        noted: paste::Reader::default(),
        was_writing: false,
        held: None,
        taken: None,
        is_nudged: false,
        given: (size.ws_col as usize - left - panel, 0),
        drawn: (left, size.ws_col as usize - left - panel, 0),
    };
    // Whatever fails in our own code, the session goes on. From then on it is Codex and nothing else.
    let code = loop {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.run(signals))) {
            Ok(code) => break code,
            Err(_) => app.step_aside(),
        }
    };
    app.voice.close();
    app.speaker.hush();
    app.skin.player.shut();
    if pty::in_foreground() {
        app.raw.off();
    }
    Ok(code)
}

/// Whether the terminal still shows what we think.
#[derive(Default)]
struct Probe {
    asked_at: i64,
    sent_at: i64,
    /// Where the cursor was then.
    place: (usize, usize),
    is_doubted: bool,
    is_idle: bool,
    /// A terminal that never answers is not asked any more.
    silent: usize,
    /// The numbers of our last question about pictures and of the last one that was answered.
    asked: u32,
    seen: u32,
    /// The window may still be putting itself together, so the pictures are drawn a second time.
    again: bool,
}

impl Probe {
    fn due(&self) -> i64 {
        self.asked_at + if self.is_idle { 500 } else { 250 }
    }

    /// Returns whether a question in between was lost. A hidden window hears nothing and later comes back without its pictures.
    fn saw(&mut self, number: u32) -> bool {
        let is_lost = number > self.seen + 1;
        self.seen = number;
        std::mem::replace(&mut self.again, is_lost) || is_lost
    }
}

impl App {
    fn run(&mut self, signals: i32) -> i32 {
        let mut buffer = vec![0; 1 << 16];
        loop {
            let time = now();
            let due = [
                self.hold_until,
                self.frame_at,
                self.suspend_at,
                self.recall.due,
                self.esc_until,
                self.answers.due,
                self.voice.due(time),
                self.probe_due(),
                self.chats_due(),
                self.skin.notes.due(),
                self.map_due(),
            ]
            .into_iter()
            .flatten()
            .min();
            let voice = self.voice.output();
            let mut fds = vec![(0, false), (self.child.master, !self.input.is_empty()), (signals, false)];
            fds.extend(voice.map(|fd| (fd, false)));
            let ready = pty::wait(&fds, due.map(|due| due - time));

            if ready[2]
                && let Some(code) = self.signal(signals)
            {
                return code;
            }
            if ready[0] {
                match pty::read(0, &mut buffer) {
                    Ok(Some(size)) => self.keys(&buffer[..size]),
                    Ok(None) => {}
                    Err(_) => return self.hang_up(),
                }
            }
            if ready[1] {
                let mut batch = Vec::new();
                while batch.len() < BATCH
                    && let Ok(Some(size)) = pty::read(self.child.master, &mut buffer)
                {
                    batch.extend_from_slice(&buffer[..size]);
                }
                if batch.is_empty() && self.input.is_empty() {
                    // Codex closed its side. Its exit code follows.
                    return self.finish(self.child.exit_code(true).unwrap_or(0));
                }
                self.codex(&batch);
            }
            if ready.get(3) == Some(&true) {
                self.voice.listen(&mut self.skin, now(), &mut self.input);
            }
            self.timers();
            self.send();
        }
    }

    fn step_aside(&mut self) {
        self.voice.close();
        self.voice = Voice::new(None);
        self.recall = Recall::default();
        self.skin.enabled = false;
        self.skin.speech = None;
        self.skin.note = None;
        self.ask_twice = false;
        self.speaker.live = false;
        self.skin.player.shut();
        (self.frame_at, self.esc_until) = (None, None);
        self.fit();
    }

    fn print(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            match pty::write(1, bytes) {
                Ok(0) => drop(pty::wait(&[(1, true)], Some(100))),
                Ok(size) => bytes = &bytes[size..],
                // The terminal is gone. Leaving closes Codex's terminal too, so it ends the same way as without us.
                Err(_) => std::process::exit(self.hang_up()),
            }
        }
    }

    fn hang_up(&mut self) -> i32 {
        self.voice.close();
        self.skin.player.shut();
        self.skin.notes.shut();
        std::process::exit(129)
    }

    /// Hands as many keys to Codex as it takes right now.
    fn send(&mut self) {
        while !self.input.is_empty() {
            match pty::write(self.child.master, &self.input) {
                Ok(0) => return,
                Ok(size) => drop(self.input.drain(..size)),
                Err(_) => self.input.clear(),
            }
        }
    }

    fn keys(&mut self, input: &[u8]) {
        let time = now();
        let (rest, answers) = self.answers.split(input, self.skin.screen.asked > 0, time);
        for answer in answers {
            if let Some(place) = answer.strip_prefix(b"\x1b[?") {
                self.probed(place, time);
            } else if let Some(number) = answer.strip_prefix(SIGHT.as_bytes()) {
                let number = String::from_utf8_lossy(&number[..number.len().min(6)]).parse().unwrap_or(0);
                self.answers.sight = number < self.probe.asked;
                if self.probe.saw(number) {
                    self.skin.come_back();
                    self.repaint(time);
                }
            } else if self.skin.color(&answer) {
                self.input.extend_from_slice(&answer);
            } else {
                self.answers.expected = self.answers.expected.saturating_sub(1);
                self.repaint(time);
            }
        }
        let rest = self.places(rest);
        if !rest.is_empty() {
            self.typed(&rest, time);
        }
    }

    fn typed(&mut self, key: &[u8], time: i64) {
        if self.noted.is_inside {
            if self.skin.notes.is_open() {
                self.for_notes(key, time);
                return self.repaint(time);
            }
            // The sheet has closed in the middle of it. The rest belongs to nobody.
            (self.noted, self.swallows) = (paste::Reader::default(), true);
        }
        if self.swallows {
            self.swallow_paste(key);
            return;
        }
        self.skin.notice(key, time);
        // You always have the first word.
        if !keys::is_quiet(key) {
            self.command = None;
            self.speaker.hush();
            self.voice.forget(CLEARED);
        }
        if keys::is_escape(key) || key == b"\x03" {
            self.stopped_at = time;
        } else if !keys::is_quiet(key) {
            self.clears = false;
        }
        let mut key = key;
        let own;
        let (rest, changed);
        if !self.pasting {
            for part in keys::parts(key) {
                match part {
                    b"\x1b[I" => {
                        (self.here, self.skin.is_alone) = (Some(true), false);
                        if self.probe.seen == 0 {
                            // Maybe it was hidden from the start.
                            self.probe.asked = 0;
                        }
                        self.ask_colors(time);
                        self.skin.come_back();
                        self.repaint(time);
                    }
                    b"\x1b[O" => (self.here, self.skin.is_alone) = (Some(false), true),
                    b"\r" => self.skin.pictures.send(&self.skin.screen, self.skin.composer),
                    _ => {}
                }
            }
            if self.is_for_deck(key, time) {
                return self.repaint(time);
            }
            let kept;
            if let Some(left) = self.for_edges(key, time) {
                if left.is_empty() {
                    return;
                }
                kept = left;
                key = &kept;
            }
            if let Some(left) = self.for_chats(key, time) {
                self.repaint(time);
                if left.is_empty() {
                    return;
                }
                own = left;
                key = &own;
            }
            let clicked = keys::parts(key).into_iter().filter_map(keys::mouse).filter(keys::Mouse::is_left_down).find_map(|mouse| self.skin.slash.at(mouse.x, mouse.y));
            if let Some(name) = clicked.filter(|_| self.skin.enabled && !self.skin.pictures.is_open()) {
                return self.run_own(name, self.skin.slash.letters(), time);
            }
            if self.skin.board.is_on && self.skin.panel > 0 && !self.skin.pictures.is_open() {
                let first = self.skin.screen.grid.cols - self.skin.panel;
                for mouse in keys::parts(key).into_iter().filter_map(keys::mouse).filter(|mouse| mouse.is_left_down() && mouse.x >= first) {
                    if let Some(level) = self.skin.board.click((mouse.x, mouse.y), time) {
                        self.config.level = level;
                        let _ = config::set("chess_level", &(level + 1).to_string());
                    }
                    self.repaint(time);
                }
            }
            // What happens on the right side is not for Codex.
            let cols = self.skin.screen.grid.cols - self.skin.panel;
            let all = [&self.tail[..], key].concat();
            let has = |what: &[u8]| find(&all, what).is_some();
            let left = self.skin.left;
            let is_mouse = left + self.skin.panel > 0 && !self.skin.pictures.is_open() && has(b"\x1b[<") && !has(paste::START);
            let inside = if is_mouse { keys::parts(key).into_iter().filter_map(|part| keys::within(part, left..cols)).flatten().collect() } else { key.to_vec() };
            let (kept, mut is_new) = self.skin.pictures.handle(&inside, time);
            let is_ours = self.skin.enabled && self.skin.screen.alternate && !self.skin.screen.away && !self.skin.pictures.is_open() && !has(paste::START);
            let kept = if is_ours {
                let (kept, is_changed) = self.skin.work.handle(&kept, self.skin.composer.is_some() && !self.skin.painter.is_split);
                is_new |= is_changed;
                kept
            } else {
                kept
            };
            // Codex counts from its own first column.
            (rest, changed) = if is_mouse { (keys::parts(&kept).into_iter().flat_map(|part| keys::from_column(part, left)).collect(), is_new) } else { (kept, is_new) };
            if changed {
                self.repaint(time);
            }
            if rest.is_empty() {
                return;
            }
            key = &rest;
        }
        // An Esc that was held back turns out to be the first half of an arrow or another special key.
        if !self.clears && self.esc_until.is_some_and(|until| time - (until - ESC_MS) < SPLIT_MS) && key.starts_with(b"[") {
            self.input.push(0x1b);
        }
        if !self.pasting
            && let Some(paste) = paste::picture(key)
        {
            self.voice.take_over(&mut self.skin, time);
            self.skin.pictures.pasted(paste.files, time);
            return self.input.extend_from_slice(&paste.send);
        }
        if !self.pasting
            && self.skin.composer.is_some()
            && let Some(paste) = paste::video(key)
        {
            // Codex gets the path, and you see the video.
            self.voice.take_over(&mut self.skin, time);
            self.input.extend_from_slice(&paste.send);
            return self.play(paste.files, time);
        }
        if self.is_pasting(key) {
            self.voice.take_over(&mut self.skin, time);
            self.recall.before(key, &self.skin, time, &mut self.input);
            return self.input.extend_from_slice(key);
        }
        let act = if self.skin.enabled && self.skin.composer.is_some() { self.skin.slash.handle(key, self.skin.frames) } else { None };
        match act {
            Some(slash::Act::Moved) => return self.repaint(time),
            Some(slash::Act::Complete(name)) => {
                let rest = self.skin.slash.missing(name);
                return self.input.extend_from_slice(rest.as_bytes());
            }
            Some(slash::Act::Run(name)) => return self.run_own(name, self.skin.slash.letters(), time),
            None => {}
        }
        if keys::is_enter(key)
            && let Some((command, letters)) = self.skin.own_command()
        {
            return self.run_own(command, letters, time);
        }
        if keys::is_enter(key)
            && let Some(paths) = self.skin.asked_video()
        {
            self.input.extend_from_slice(CLEAR_BOX);
            match paths.iter().find_map(|path| paste::video_at(path)) {
                Some(file) => self.play(vec![file], time),
                None => {
                    self.voice.note("there is no video at that place", time);
                    self.open_deck(Page::Videos, time);
                }
            }
            return self.repaint(time);
        }
        if self.voice.handle(key, &mut self.skin, time, &mut self.input) || self.holds_escape(key, time) {
            return;
        }
        self.recall.before(key, &self.skin, time, &mut self.input);
        self.input.extend_from_slice(key);
        if keys::has_suspend(key) {
            self.suspend_until = time + SUSPEND_MS;
            self.recent.clear();
        } else if self.suspend_until - time < SUSPEND_MS - 100 && !keys::is_quiet(key) {
            // Codex did not act on it, and now something else is going on.
            self.suspend_until = 0;
        }
    }

    /// One of our commands. Its name goes from the box again.
    fn run_own(&mut self, command: &str, letters: usize, time: i64) {
        self.input.extend(std::iter::repeat_n(0x7f, letters));
        match command {
            TALK => self.talk(time),
            NOTES => self.open_notes(time),
            MAP => self.open_map(time),
            STEPS => self.flip("steps", time),
            CHESS => self.turn_board(time),
            PANEL => self.turn(Door::Panel, time),
            CHATS => self.turn(Door::Chats, time),
            SUIT => self.voice.note("the suit is gone. /steps shows every step instead", time),
            PLAY => self.open_deck(Page::Videos, time),
            _ => self.open_deck(Page::Main, time),
        }
        self.repaint(time);
    }

    /// The deck opens with its key and with a click on your assistant. While it is open, all keys and clicks are for it.
    fn is_for_deck(&mut self, key: &[u8], time: i64) -> bool {
        // The key was meant for our panel. It must not answer the question that has just taken its place.
        if time < self.rests_until && !keys::is_passive(key) {
            if self.was_writing {
                self.rests_until = time + REST_MS;
            }
            self.swallow_paste(key);
            return true;
        }
        if !self.skin.enabled {
            return false;
        }
        if self.skin.player.is_open() {
            if !self.swallow_paste(key) {
                self.skin.player.handle(key);
                self.pass_reports(key);
            }
            return true;
        }
        if self.skin.notes.is_open() {
            self.for_notes(key, time);
            return true;
        }
        if self.skin.map.is_open() {
            if !self.swallow_paste(key) {
                if let Some(map::Wish::Ask(question)) = self.skin.map.handle(key, time) {
                    keys::paste(&question, &mut self.input);
                }
                self.pass_reports(key);
            }
            return true;
        }
        if !self.skin.deck.is_open() {
            let parts = keys::parts(key);
            let mut clicks = parts.iter().filter_map(|part| keys::mouse(part)).filter(|mouse| mouse.is_left_down()).map(|mouse| (mouse.x, mouse.y));
            let click = clicks.next().filter(|_| !self.skin.pictures.is_open());
            let is_there = self.skin.screen.alternate && !self.skin.screen.away;
            let door = click.and_then(|(x, y)| self.skin.door(x, y)).or(keys::is_panel(key).then_some(Door::Panel));
            if let Some(door) = door.filter(|door| is_there && *door != Door::Deck) {
                self.turn(door, time);
                return true;
            }
            let is_asked = keys::is_deck(key) || door == Some(Door::Deck) || click.is_some_and(|(x, y)| self.skin.stage.is_at(x, y));
            let is_wanted = self.skin.is_deck_free() && !self.skin.pictures.is_open() && is_asked;
            if is_wanted {
                self.open_deck(Page::Main, time);
            }
            return is_wanted;
        }
        // Pasted text could hold an Enter. Only a dropped video means something here.
        if self.swallow_paste(key) {
            if let Some(paste) = paste::video(key).filter(|_| self.skin.deck.takes_videos()) {
                self.play(paste.files, time);
            }
            return true;
        }
        self.pass_reports(key);
        for act in self.skin.deck.handle(key, time) {
            self.act(act, time);
        }
        true
    }

    /// Codex still wants to know what the terminal says by itself.
    fn pass_reports(&mut self, key: &[u8]) {
        for part in keys::parts(key).into_iter().filter(|part| keys::is_report(part) && keys::mouse(part).is_none()) {
            self.input.extend_from_slice(part);
        }
    }

    fn open_deck(&mut self, page: Page, time: i64) {
        // What you saw last comes first.
        let folder = player::videos_in(&self.skin.folder);
        self.skin.deck.videos = self.seen.iter().cloned().chain(folder.into_iter().filter(|file| !self.seen.contains(file))).collect();
        self.skin.deck.talks = self.voice.is_live();
        self.skin.deck.show(page, time);
    }

    fn open_notes(&mut self, time: i64) {
        let size = pty::size();
        if (size.ws_col as usize) < notes::LEAST.0 || (size.ws_row as usize) < notes::LEAST.1 {
            return self.voice.note(&format!("notes need a window of {} columns and {} rows", notes::LEAST.0, notes::LEAST.1), time);
        }
        self.skin.deck.shut();
        self.skin.notes.show(&self.skin.folder);
    }

    /// What you do on the sheet for notes.
    fn for_notes(&mut self, input: &[u8], time: i64) {
        for piece in self.noted.read(input) {
            let key = match piece {
                paste::Piece::Text(text) => {
                    self.skin.notes.add(&text, time);
                    continue;
                }
                paste::Piece::Keys(key) => key,
            };
            for wish in self.skin.notes.handle(&key, time) {
                match wish {
                    notes::Wish::Hand(text) => keys::paste(&text, &mut self.input),
                    notes::Wish::Answer => {
                        let answer = self.skin.answer_you_see();
                        self.skin.notes.add_answer(&answer, time);
                    }
                    notes::Wish::Copy(bytes) => self.print(&bytes),
                }
            }
            self.pass_reports(&key);
        }
        self.pasting = self.noted.is_inside;
    }

    fn open_map(&mut self, time: i64) {
        let size = pty::size();
        if (size.ws_col as usize) < map::LEAST.0 || (size.ws_row as usize) < map::LEAST.1 {
            return self.voice.note(&format!("the map needs a window of {} columns and {} rows", map::LEAST.0, map::LEAST.1), time);
        }
        self.skin.deck.shut();
        self.skin.map.show(self.skin.folder.clone(), time);
    }

    fn play(&mut self, files: Vec<PathBuf>, time: i64) {
        self.skin.deck.shut();
        let Some(file) = files.into_iter().next() else { return };
        self.seen.retain(|seen| *seen != file);
        self.seen.insert(0, file.clone());
        self.seen.truncate(MOST_SEEN);
        match () {
            _ if !self.skin.painter.pictures => self.voice.note("Video needs a terminal with pictures, such as kitty or Ghostty", time),
            _ if !player::is_ready() => self.voice.note("Video needs ffmpeg: brew install ffmpeg", time),
            _ => self.skin.player.show(file, time),
        }
    }

    fn act(&mut self, act: Act, time: i64) {
        match act {
            Act::Side if self.skin.painter.is_split => self.input.extend_from_slice(SWITCH_SIDE),
            Act::Side => self.order("/side".into(), time),
            // While Codex works, Esc would stop it.
            Act::Rewind if self.at_work => self.voice.note("you can go back when Codex is done", time),
            Act::Rewind => {
                self.skin.sidebar.forget();
                self.input.extend_from_slice(GO_BACK);
            }
            Act::Command(command) => self.order(command.into(), time),
            Act::Talk if self.voice.is_live() => {
                self.voice.leave(&mut self.skin);
                self.voice.note("Live talk is off", time);
            }
            Act::Talk if self.skin.has_voice => self.talk(time),
            Act::Talk => self.voice.note("Live talk needs macOS 26, and Voice switched on", time),
            Act::Try(name, value) => self.wear(name, value),
            Act::Keep(name, value) => {
                self.wear(name, value);
                match name {
                    "theme" => self.skin.deck.theme = value.into(),
                    _ => self.skin.deck.avatar = value.into(),
                }
                let _ = config::set(name, &format!("\"{value}\""));
            }
            Act::Flip(name) => self.flip(name, time),
            Act::Play(file) => self.play(vec![file], time),
            Act::Panel => self.turn(Door::Panel, time),
            Act::Chats if self.skin.left > 0 => self.skin.chats.focus(),
            Act::Chats => self.turn(Door::Chats, time),
            Act::Map => self.open_map(time),
            Act::Notes => self.open_notes(time),
            Act::Chess => self.turn_board(time),
            Act::Page(_) => {}
        }
    }

    /// Types a command. Its Enter follows when Codex has it in the box.
    fn order(&mut self, command: String, time: i64) {
        if ELSEWHERE.iter().any(|name| command.starts_with(name)) {
            self.skin.sidebar.forget();
        }
        keys::paste(&command, &mut self.input);
        self.command = Some((command, time + COMMAND_MS));
    }

    fn wear(&mut self, name: &str, value: &str) {
        if name == "theme" {
            return self.skin.theme.restyle(value);
        }
        let avatar = Avatar::named(value);
        self.skin.painter.avatar = Some(avatar);
        self.skin.stage.cast(avatar.name);
    }

    /// Opens or closes the chess board on the right side. It is only there when you ask for it.
    fn turn_board(&mut self, time: i64) {
        let size = pty::size();
        if self.skin.board.is_on {
            self.skin.board.close();
        } else if board::width(size.ws_col as usize, size.ws_row as usize) == 0 {
            let (cols, rows) = board::least();
            return self.voice.note(&format!("chess needs a window of {cols} columns and {rows} rows"), time);
        } else {
            self.skin.board.level = self.config.level;
            self.skin.board.open();
        }
        self.fit();
    }

    /// Opens or closes a side. The next tab starts the way you leave it.
    fn turn(&mut self, door: Door, time: i64) {
        if door == Door::Board || door == Door::Panel && self.skin.board.is_on {
            return self.turn_board(time);
        }
        let size = pty::size();
        let (cols, rows) = (size.ws_col as usize, size.ws_row as usize);
        let (name, other, is_shown, room) = match door {
            Door::Chats => ("chats", "panel", self.skin.left > 0, chats::width(cols, rows, 0)),
            _ => ("panel", "chats", self.skin.panel > 0, sidebar::width(cols, rows)),
        };
        if !is_shown && (room == 0 || self.config.is_on("zen") || self.skin.is_strange && door == Door::Chats) {
            return self.voice.note(
                match door {
                    Door::Chats if self.skin.is_strange => "the left side needs a newer Moonstone for this Codex. /resume shows your chats",
                    Door::Chats => "this side needs a wider window: 136 columns and 16 rows",
                    _ => "this side needs a wider window: 150 columns and 28 rows",
                },
                time,
            );
        }
        // Where both do not fit, the one you ask for wins.
        if !is_shown && self.config.is_on(other) && chats::width(cols, rows, sidebar::width(cols, rows)) == 0 {
            self.flip(other, time);
        }
        if self.config.is_on(name) == is_shown {
            self.flip(name, time);
        }
        if door == Door::Chats && !is_shown {
            self.skin.chats.focus();
        }
    }

    /// The edge of a side follows the mouse, and two clicks give the side its normal width again. Returns what was not meant for it, or
    /// nothing when none of it was.
    fn for_edges(&mut self, key: &[u8], time: i64) -> Option<Vec<u8>> {
        let is_there = self.skin.enabled && self.skin.screen.alternate && !self.skin.screen.away && !self.skin.pictures.is_open();
        if !is_there || find(&[&self.tail[..], key].concat(), paste::START).is_some() {
            return None;
        }
        let (mut others, mut is_taken) = (Vec::new(), false);
        let old = self.skin.edge;
        for part in keys::parts(key) {
            let Some(mouse) = keys::mouse(part) else {
                others.extend_from_slice(part);
                continue;
            };
            let near = self.skin.edge_at(mouse.x);
            match (self.held, near) {
                (Some((side, _, beside)), _) if mouse.is_drag() => {
                    let other = if side == Side::Chats { self.skin.panel } else { self.skin.left };
                    let x = if side == Side::Chats { mouse.x + beside } else { mouse.x.saturating_sub(beside) };
                    self.config.widths[side as usize] = sides::width_at(self.skin.screen.grid.cols, side, x, other) - self.nudge(side);
                }
                (None, Some(side)) if mouse.is_left_down() => {
                    let edge = if side == Side::Chats { self.skin.left - 1 } else { self.skin.screen.grid.cols - self.skin.panel };
                    self.held = Some((side, self.config.widths[side as usize], edge.abs_diff(mouse.x)));
                    if self.taken.take_if(|(last, at)| *last == side && time - *at < TWICE_MS).is_some() {
                        self.config.widths[side as usize] = 0;
                    } else {
                        self.taken = Some((side, time));
                    }
                }
                (Some(_), _) => {
                    self.let_go();
                    if !mouse.is_left_up() {
                        others.extend_from_slice(part);
                    }
                }
                _ => {
                    others.extend_from_slice(part);
                    self.skin.edge = near;
                    continue;
                }
            }
            self.skin.edge = self.held.map(|held| held.0).or(near);
            is_taken = true;
        }
        if is_taken {
            self.fit();
        }
        if self.skin.edge != old {
            self.repaint(time);
        }
        is_taken.then_some(others)
    }

    /// The next tab begins with the same width.
    fn let_go(&mut self) {
        let Some((side, before, _)) = self.held.take() else { return };
        self.fit();
        let is = if side == Side::Chats { self.skin.left } else { self.skin.panel } - self.nudge(side);
        let width = &mut self.config.widths[side as usize];
        if *width != before {
            // Not where the mouse was, but how wide the side has become.
            *width = if *width == 0 { 0 } else { is };
            let _ = config::set(SIDES[side as usize].0, &width.to_string());
        }
    }

    /// What you do on the left side. Returns what was not meant for it, or nothing when none of it was.
    fn for_chats(&mut self, key: &[u8], time: i64) -> Option<Vec<u8>> {
        if self.skin.left == 0 || !self.skin.enabled || self.skin.screen.away || self.skin.pictures.is_open() {
            return None;
        }
        if self.skin.chats.is_focused && self.swallow_paste(key) {
            return Some(Vec::new());
        }
        let (mut others, mut is_taken) = (Vec::new(), false);
        for part in keys::letters(key) {
            let (is_ours, go) = self.skin.chats.handle(part, self.skin.left);
            if !is_ours {
                others.extend_from_slice(part);
            }
            is_taken |= is_ours;
            match go {
                Some(_) if !self.skin.is_box_empty() => {
                    self.skin.chats.forget();
                    self.voice.note("send your text or clear it first, then choose a chat", time);
                }
                Some(Go::New) => self.order("/new".into(), time),
                Some(Go::Open(id)) => self.order(format!("/resume {id}"), time),
                None => {}
            }
        }
        is_taken.then_some(others)
    }

    fn probe_due(&self) -> Option<i64> {
        (self.skin.enabled && self.skin.screen.alternate && (self.asks_for_place() || self.asks_for_pictures())).then(|| self.probe.due())
    }

    /// A terminal that has never answered does not know the question.
    fn asks_for_pictures(&self) -> bool {
        self.skin.painter.pictures && (self.probe.seen > 0 || self.probe.asked < MOST_ASKED)
    }

    /// Nobody can wipe the window with a key while you are somewhere else.
    fn asks_for_place(&self) -> bool {
        self.probe.silent < 3 && self.here != Some(false)
    }

    fn chats_due(&self) -> Option<i64> {
        (self.skin.left > 0 && (self.here != Some(false) || !self.skin.chats.is_read)).then(|| self.skin.chats.due())
    }

    /// The column that this side has more than it needs.
    fn nudge(&self, side: Side) -> usize {
        usize::from(self.is_nudged && (side != Side::Chats || self.skin.panel == 0))
    }

    /// Nobody looks at the map while you are in another window.
    fn map_due(&self) -> Option<i64> {
        self.skin.map.due().filter(|_| self.here != Some(false))
    }

    /// Codex waits for the place of its cursor, whatever else the keys do right now.
    fn places(&mut self, input: Vec<u8>) -> Vec<u8> {
        if self.skin.screen.places == 0 || self.pasting {
            return input;
        }
        let left = if self.skin.is_moved() { self.skin.left } else { 0 };
        let mut rest = Vec::with_capacity(input.len());
        for part in keys::parts(&input) {
            match keys::place_from_column(part, left).filter(|_| self.skin.screen.places > 0) {
                Some(place) => {
                    self.skin.screen.places -= 1;
                    self.input.extend(place);
                }
                None => rest.extend_from_slice(part),
            }
        }
        rest
    }

    /// A switch works at once and stays like that.
    fn flip(&mut self, name: &str, time: i64) {
        let on = self.config.flip(name);
        let painter = &mut self.skin.painter;
        match name {
            "motion" => painter.motion.still = !on,
            "hud" => painter.hud = on,
            "zen" => {
                painter.zen = on;
                self.fit();
            }
            "panel" | "chats" => self.fit(),
            "sound" => self.sound.turn(on),
            "speak" => {
                self.speaker.on = on;
                self.greeted = true;
                self.speaker.say(&persona::ready(&self.skin.you, time));
            }
            "steps" => {
                self.skin.work.turn_around();
                self.voice.note(if on { "every step in full. /steps goes back" } else { "Codex's own rows. /steps shows every step" }, time);
            }
            "wait_for_me" => self.wait_for_me = on,
            "ask_twice" => self.ask_twice = on,
            "voice" => {
                self.voice.close();
                self.voice = Voice::new(self.helper.clone().filter(|_| on));
                self.skin.has_voice = on && self.helper.is_some();
            }
            _ => {}
        }
        self.skin.deck.on = self.config.switches();
        let _ = config::set(name, &on.to_string());
    }

    /// Starts the conversation.
    fn talk(&mut self, time: i64) {
        if self.skin.is_codex_talking() {
            self.voice.note("Codex's own voice is on. /voice stop ends it", time);
        } else if self.voice.begin(&mut self.skin, time) {
            (self.speaker.live, self.greeted) = (true, true);
            self.speaker.say(&persona::ready(&self.skin.you, time));
        }
        self.repaint(time);
    }

    /// Whether it is your turn to speak.
    fn room(&mut self) -> Room {
        match () {
            _ if self.speaker.is_talking() => Room::Speaking,
            _ if self.at_work => Room::Busy,
            _ if self.here == Some(false) || self.skin.deck.is_open() || self.skin.player.is_open() || !self.skin.is_box_empty() || self.skin.is_codex_talking() => Room::Taken,
            _ => Room::Free,
        }
    }

    /// Codex asks for the colors only once, when it starts. Asking again when you come back to the window is how a change between
    /// light and dark is noticed.
    fn ask_colors(&mut self, time: i64) {
        if self.answers.expected == 0 && time - self.asked_at > ASK_MS && self.skin.can_ask() {
            self.asked_at = time;
            self.answers.expected = 2;
            self.print(b"\x1b]11;?\x1b\\\x1b]10;?\x1b\\");
        }
    }

    /// What follows from the screen Codex shows now.
    fn look(&mut self, time: i64) {
        if std::mem::take(&mut self.skin.interrupted) {
            (self.rests_until, self.was_writing) = (time + REST_MS, std::mem::take(&mut self.skin.was_writing));
        }
        let painter = &self.skin.painter;
        let news = self.sound.watch(painter.motion.is_busy(), painter.needs_you, self.here.map(|here| !here), time);
        let at_work = painter.motion.is_busy() || painter.needs_you;
        let has_ended = std::mem::replace(&mut self.at_work, at_work) && !at_work;
        if has_ended {
            self.voice.answered();
            // Without the activity in the title nobody knows whether this was the end or only the start of the answer.
            if self.voice.is_live() && !self.skin.screen.tells_running {
                self.voice.leave(&mut self.skin);
                self.voice.note("Live talk needs activity in tui.terminal_title", time);
            }
        }
        if self.speaker.is_on() {
            let Skin { you, name, painter, .. } = &self.skin;
            if !self.greeted && self.skin.composer.is_some() {
                self.greeted = true;
                self.speaker.say(&persona::hello(you, name));
            }
            match news {
                Some(News::Asks) => self.speaker.say(&persona::question(you, &painter.question)),
                // You stopped it yourself, so there is nothing to tell.
                _ if time - self.stopped_at < STOPPED_MS => {}
                _ if self.voice.is_live() && has_ended => self.speaker.say(&persona::read_out(&self.skin.answer_to_read())),
                _ if self.voice.is_live() => {}
                Some(News::Done) => {
                    let answer = persona::first_sentence(&self.skin.last_answer());
                    self.speaker.say(if answer.is_empty() { "Done." } else { &answer });
                }
                None => {}
            }
        }
        if let Some((command, until)) = &self.command
            && (time > *until || self.skin.holds(command))
        {
            let until = *until;
            self.command = None;
            // While Codex works a question can open at any moment. That Enter has to be yours.
            if time <= until && !self.at_work {
                self.input.push(b'\r');
            } else if time <= until {
                self.voice.note("press enter to go", time);
            }
        }
        let is_talking = self.speaker.is_talking();
        let painter = &mut self.skin.painter;
        painter.motion.talk(is_talking, time);
        if self.wait_for_me && painter.counting && time - self.waited_at > WAITED_MS {
            // Any key stops the countdown. This one exists on no keyboard and does nothing else.
            self.waited_at = time;
            self.input.extend_from_slice(NO_KEY);
        }
    }

    /// A long paste arrives in pieces. When a panel of ours took its start, the rest must not reach Codex as keys.
    fn swallow_paste(&mut self, key: &[u8]) -> bool {
        let is_paste = self.is_pasting(key);
        self.swallows = self.pasting;
        is_paste
    }

    /// Pasted text can hold anything and can arrive in pieces. It is never read as keys.
    fn is_pasting(&mut self, key: &[u8]) -> bool {
        // A mark can be cut in two as well.
        let all = [&self.tail[..], key].concat();
        let last = |mark: &[u8]| all.windows(mark.len()).rposition(|part| part == mark);
        let (start, end) = (last(paste::START), last(paste::END));
        self.tail = all[all.len().saturating_sub(paste::START.len() - 1)..].to_vec();
        let inside = self.pasting || start.is_some();
        self.pasting = if start.is_some() || end.is_some() { start > end } else { self.pasting };
        inside
    }

    /// Esc twice clears what you typed. The first one also reaches Codex, where it closes a menu.
    ///
    /// With `ask_twice`, the first Esc while Codex works only asks, and so does the first Ctrl+C that would quit. It never touches menus:
    /// those are open when the box is not a plain line.
    fn holds_escape(&mut self, key: &[u8], time: i64) -> bool {
        if keys::is_passive(key) {
            return false;
        }
        let first = self.esc_until.take().is_none_or(|until| time > until);
        self.skin.note = None;
        let focused = self.skin.composer.is_some_and(|composer| composer.focused);
        if !keys::is_escape(key) {
            self.cleared_at = 0;
        } else if focused && time - self.cleared_at < HASTE_MS {
            return true;
        }
        let motion = &self.skin.painter.motion;
        if keys::is_escape(key) && !motion.is_busy() && !motion.just_ended(time) && self.skin.has_draft() {
            let is_held = key.ends_with(b":2u");
            if std::mem::replace(&mut self.clears, true) && !first && !is_held {
                (self.clears, self.cleared_at) = (false, time);
                self.input.extend_from_slice(CLEAR_BOX);
                self.voice.note(CLEARED, time);
                return true;
            }
            self.esc_until = Some(time + ESC_MS);
            self.skin.note = Some("esc again to clear".into());
            self.repaint(time);
            return false;
        }
        if !self.ask_twice || !first {
            return false;
        }
        let line = self.skin.typed();
        let note = match self.skin.painter.motion.is_busy() {
            true if line.is_some() && keys::is_escape(key) => "press esc again to stop",
            false if line.as_deref() == Some("") && keys::is_interrupt(key) => "press ctrl+c again to quit",
            _ => return false,
        };
        self.esc_until = Some(time + ESC_MS);
        self.skin.note = Some(note.into());
        self.repaint(time);
        true
    }

    fn codex(&mut self, bytes: &[u8]) {
        let time = now();
        if (time < self.suspend_until || self.suspend_at.is_some()) && !bytes.is_empty() {
            let before = self.recent.len();
            self.recent.extend_from_slice(bytes);
            if let Some(left) = find(&self.recent, LEAVE_SCREEN) {
                if let Some(back) = find(&self.recent[left..], TAKE_SCREEN) {
                    let cut = (left + back).saturating_sub(before);
                    self.show(&bytes[..cut], time);
                    self.suspend();
                    return self.show(&bytes[cut..], now());
                }
                let left_at = *self.left_at.get_or_insert(time);
                self.suspend_at = Some((time + LAST_BYTES_MS).min(left_at + LAST_BYTES_MAX_MS));
            }
        }
        self.show(bytes, time);
    }

    fn show(&mut self, bytes: &[u8], time: i64) {
        let mut out = Vec::with_capacity(bytes.len() * 2);
        self.skin.feed(bytes, time, &mut out);
        // Right after a change it can still be a frame from before.
        if self.skin.frames != self.drawn.2 && time - self.given.1 > IN_FLIGHT_MS {
            self.drawn = (self.skin.left, self.given.0, self.skin.frames);
        }
        self.hold_until = self.skin.held_until(time);
        self.print(&out);
        self.look(time);
        self.animate(time);
        self.fit();
    }

    /// Short animations run on their own small timer. When none is running, nothing is sent and nothing wakes up.
    fn animate(&mut self, time: i64) {
        if self.skin.is_moving(time) {
            self.frame_at.get_or_insert(time + FRAME_MS);
        }
    }

    fn timers(&mut self) {
        let time = now();
        let is_due = |due: Option<i64>| due.is_some_and(|due| time >= due);
        if is_due(self.suspend_at) {
            self.suspend();
        }
        if is_due(self.hold_until) {
            self.hold_until = None;
            let mut out = Vec::new();
            self.skin.flush(time, &mut out);
            self.print(&out);
            self.look(time);
        }
        if is_due(self.answers.due) {
            let key = self.answers.give_up();
            if !key.is_empty() {
                self.typed(&key, time);
            }
        }
        if self.chats_due().is_some() && self.skin.chats.follow(time) {
            self.repaint(time);
        }
        self.look_after_screen(time);
        if self.map_due().is_some() {
            self.skin.map.tick(time);
        }
        if self.skin.notes.tick(time) {
            self.repaint(time);
        }
        if self.skin.notes.has_trouble() {
            self.voice.note("your notes cannot be saved right now. They are still there in /notes", time);
        }
        if is_due(self.recall.due) {
            self.recall.restore(&self.skin, &mut self.input);
        }
        if is_due(self.esc_until) {
            self.esc_until = None;
            self.clears = false;
            self.skin.note = None;
            self.repaint(time);
        }
        if self.voice.is_live() {
            let room = self.room();
            self.voice.enter(room, time);
        }
        self.speaker.live = self.voice.is_live();
        let speaking = self.voice.is_live() || self.skin.speech.is_some() || (self.skin.note.is_some() && self.esc_until.is_none());
        if speaking || self.voice.due(time).is_some() {
            self.voice.tick(&mut self.skin, time, &mut self.input);
            self.repaint(time);
        } else if is_due(self.frame_at) {
            self.repaint(time);
        }
        // Whatever still has to settle always gets its next step, also when Codex says nothing more.
        self.animate(time);
    }

    /// Cmd+K, which is also the Windows key with K, wipes the window in many terminals. Nobody tells Codex or us, so the terminal is asked where
    /// its cursor is.
    fn look_after_screen(&mut self, time: i64) {
        if self.answers.place && time - self.probe.sent_at > ANSWER_MS {
            self.answers.place = false;
            self.probe.silent += 1;
        }
        if !self.probe_due().is_some_and(|due| time >= due) {
            return;
        }
        let screen = &self.skin.screen;
        self.probe.asked_at = time;
        self.probe.is_idle = time - self.skin.painter.motion.key_at > IDLE_MS;
        let is_free = self.skin.enabled && screen.alternate && !screen.away && !screen.in_frame && screen.at_rest() && !self.skin.is_holding();
        self.answers.sight &= self.asks_for_pictures();
        if is_free && self.asks_for_pictures() {
            self.probe.asked = (self.probe.asked + 1) % 1_000_000;
            self.answers.sight = true;
            self.print(format!("{SIGHT}{:06},s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\", self.probe.asked).as_bytes());
        }
        if is_free && self.asks_for_place() && !self.answers.place {
            self.probe.place = self.skin.screen.cursor();
            self.answers.place = true;
            self.probe.sent_at = time;
            self.print(b"\x1b[?6n");
        }
    }

    /// The terminal tells where its cursor is: `12;40R`.
    fn probed(&mut self, answer: &[u8], time: i64) {
        self.answers.place = false;
        self.probe.silent = 0;
        let text = String::from_utf8_lossy(answer);
        // Some terminals add the number of a page.
        let numbers: Vec<usize> = text.trim_end_matches('R').split(';').filter_map(|number| number.parse().ok()).collect();
        let place = numbers.first().zip(numbers.get(1)).map(|(row, column)| (*column, *row));
        let (x, y) = self.probe.place;
        // A wiped window keeps the line with the cursor and moves it to the top.
        let is_wiped = place == Some((x + 1, 1)) && y > 1;
        if !is_wiped || !std::mem::replace(&mut self.probe.is_doubted, is_wiped) {
            self.probe.is_doubted = is_wiped;
            self.probe.asked_at = if is_wiped { 0 } else { self.probe.asked_at };
            return;
        }
        self.probe.is_doubted = false;
        self.print(format!("\x1b[{};{}H", y + 1, x + 1).as_bytes());
        self.skin.screen.stale = true;
        self.skin.come_back();
        // Whoever presses that key next to Codex wants the menu, as everywhere else.
        if self.skin.deck.is_open() {
            self.skin.deck.shut();
        } else if self.skin.is_deck_free() && !self.skin.pictures.is_open() && !self.skin.player.is_open() {
            self.open_deck(Page::Main, time);
        }
        self.repaint(time);
    }

    fn repaint(&mut self, time: i64) {
        self.frame_at = None;
        self.skin.painter.motion.talk(self.speaker.is_talking(), time);
        let mut out = Vec::new();
        self.skin.repaint(time, &mut out);
        self.print(&out);
        self.animate(time);
        self.fit();
    }

    /// Without our look, or outside its own screen, Codex has the whole window: in an editor it has opened, for example.
    fn sides(&self, size: libc::winsize) -> (usize, usize) {
        let is_there = self.skin.enabled && !self.skin.screen.away && (self.skin.screen.alternate || self.skin.frames == 0);
        let (left, panel) = if is_there { sides(&self.config, size, self.skin.board.is_on) } else { (0, 0) };
        let left = if self.skin.is_strange { 0 } else { left };
        let more = usize::from(self.is_nudged);
        if panel > 0 { (left, panel + more) } else { (left + if left > 0 { more } else { 0 }, 0) }
    }

    fn fit(&mut self) {
        let size = pty::size();
        if self.sides(size) != (self.skin.left, self.skin.panel) {
            self.share(size);
            // What stood there goes at once, and not only when Codex has drawn again.
            self.repaint(now());
        }
    }

    /// Codex's own terminal hides its Ctrl+Z from the shell, so stop here at the point where Codex hands the screen back.
    fn suspend(&mut self) {
        (self.suspend_at, self.left_at, self.suspend_until, self.hold_until) = (None, None, 0, None);
        let mut out = Vec::new();
        self.skin.flush(now(), &mut out);
        self.print(&out);
        self.skin.player.shut();
        self.voice.leave(&mut self.skin);
        self.settle();
        if !self.child.signal(libc::SIGSTOP) {
            return;
        }
        let call_off = self.child.guard();
        self.raw.off();
        // Sleeps here until the shell continues us: with fg, or with kill, which then goes on to Codex. After bg there is
        // no terminal to draw on, so sleep again like any full-screen program.
        pty::forget_ending();
        while !pty::is_ending() {
            unsafe { libc::kill(0, libc::SIGTSTP) };
            if pty::in_foreground() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if pty::in_foreground() {
            self.raw.on();
        }
        call_off();
        self.resize();
        self.child.signal(libc::SIGCONT);
    }

    fn resize(&mut self) {
        let size = pty::size();
        self.skin.resize(size.ws_col as usize, size.ws_row as usize);
        self.skin.pictures.cell = cell_size(size);
        self.share(size);
    }

    /// Gives Codex the columns that the right side leaves.
    fn share(&mut self, size: libc::winsize) {
        let after = self.sides(size);
        // Codex only draws again when it finds another width than the last time. Otherwise nothing would move it to its new place.
        if after.0 != self.drawn.0 && self.drawn.1 == size.ws_col as usize - after.0 - after.1 {
            self.is_nudged = !self.is_nudged;
        }
        let (left, panel) = self.sides(size);
        if left != self.skin.left {
            self.skin.moved_at = Some(self.skin.frames);
        }
        (self.skin.left, self.skin.panel) = (left, panel);
        self.given = (size.ws_col as usize - left - panel, now());
        self.child.resize(narrow(size, self.skin.left + self.skin.panel));
    }

    /// Returns an exit code when it is time to leave.
    fn signal(&mut self, signals: i32) -> Option<i32> {
        let mut bytes = [0; 64];
        let size = pty::read(signals, &mut bytes).ok()??;
        for &byte in &bytes[..size] {
            match byte as i32 {
                libc::SIGWINCH => self.resize(),
                libc::SIGHUP => return Some(self.hang_up()),
                libc::SIGCHLD => {
                    if let Some(code) = self.child.exit_code(false) {
                        return Some(self.finish(code));
                    }
                }
                signal @ (libc::SIGTERM | libc::SIGINT) => drop(self.child.signal(signal)),
                _ => {}
            }
        }
        None
    }

    /// Prints what Codex said last.
    fn finish(&mut self, code: i32) -> i32 {
        let mut buffer = vec![0; 1 << 16];
        while let Ok(Some(size)) = pty::read(self.child.master, &mut buffer) {
            self.show(&buffer[..size], now());
        }
        let mut out = Vec::new();
        self.skin.flush(now(), &mut out);
        self.print(&out);
        self.settle();
        self.skin.notes.shut();
        // What could not be saved is at least on the screen of your shell.
        for text in self.skin.notes.unsaved() {
            self.print(format!("Moonstone could not save this note:\r\n{}\r\n", text.replace('\n', "\r\n")).as_bytes());
        }
        code
    }

    /// The answers to our last questions must not end up in your shell.
    fn settle(&mut self) {
        let mut buffer = [0; 256];
        let mut open = usize::from(self.answers.place) + usize::from(self.answers.sight);
        while open > 0
            && pty::wait(&[(0, false)], Some(SETTLE_MS))[0]
            && let Ok(Some(size)) = pty::read(0, &mut buffer)
        {
            let (rest, found) = self.answers.split(&buffer[..size], false, now());
            self.input.extend(rest);
            open = open.saturating_sub(found.len());
        }
        (self.answers.place, self.answers.sight) = (false, false);
    }
}

/// Columns of the chats on the left and of the right side on the right.
fn sides(config: &Config, size: libc::winsize, has_board: bool) -> (usize, usize) {
    let is_calm = config.is_on("zen");
    let right = match () {
        _ if has_board => Some(Side::Board),
        _ if config.is_on("panel") && !is_calm => Some(Side::Panel),
        _ => None,
    };
    sides::share((size.ws_col as usize, size.ws_row as usize), config.is_on("chats") && !is_calm, right, &config.widths)
}

/// The window as Codex sees it.
fn narrow(size: libc::winsize, taken: usize) -> libc::winsize {
    let cols = size.ws_col - taken as u16;
    libc::winsize { ws_col: cols, ws_xpixel: (size.ws_xpixel as u32 * cols as u32 / size.ws_col.max(1) as u32) as u16, ..size }
}

/// Pixels of one cell, or zero when the terminal does not tell.
fn cell_size(size: libc::winsize) -> (f64, f64) {
    (size.ws_xpixel as f64 / size.ws_col as f64, size.ws_ypixel as f64 / size.ws_row as f64)
}

fn find(bytes: &[u8], what: &[u8]) -> Option<usize> {
    bytes.windows(what.len()).position(|part| part == what)
}

#[cfg(test)]
mod tests {
    use super::Probe;

    #[test]
    fn notices_that_the_window_was_hidden() {
        let mut probe = Probe::default();
        let mut saw = |numbers: &[u32]| numbers.iter().map(|number| probe.saw(*number)).collect::<Vec<_>>();
        // Slow answers are answers too. Only a lost one counts, and then twice.
        assert_eq!(saw(&[1, 2, 3, 4]), [false; 4]);
        assert_eq!(saw(&[9, 10, 11, 12]), [true, true, false, false]);
        assert_eq!(saw(&[14, 17, 18, 19]), [true, true, true, false]);
        // The numbers start again one day.
        assert_eq!(saw(&[999_999, 0, 1, 2]), [true, true, false, false]);
    }
}
