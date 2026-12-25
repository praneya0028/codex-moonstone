//! Hold space to talk. Speech is drawn in gray over the input box and reaches Codex once, as a single paste on release.

mod live;

use std::io::Write;
use std::os::fd::{AsRawFd, RawFd};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use crate::skin::{Anchor, Skin, Speech};
use crate::{keys, pty};

use live::Live;
pub use live::Room;

/// A held key repeats this fast. Anything faster comes from a program that types.
const REPEAT_MS: std::ops::Range<i64> = 5..130;
const SERIES_MS: i64 = 900;
const QUICK_REPEATS: usize = 3;
pub const FRAME_MS: i64 = 16;
const PAINT_MS: i64 = 240;
const FINAL_WAIT_MS: i64 = 3000;
const RETRY_MS: i64 = 200;
/// Words that wait for the box are given up after this time.
const PATIENCE_MS: i64 = 60_000;
const NOTICE_MS: i64 = 4000;
const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

#[derive(Clone, Copy, PartialEq, Default)]
enum State {
    #[default]
    Idle,
    Recording,
    Finishing,
    /// A question from Codex covers the input box. The words wait until it is back.
    Waiting,
    Painting,
    /// In a conversation: Codex gets the words, and they need an Enter.
    Sending,
    /// In a conversation: the microphone is off until it is your turn.
    Resting,
}

#[derive(Default)]
pub struct Voice {
    helper: Option<PathBuf>,
    child: Option<Child>,
    lines: Vec<u8>,
    /// Counts recordings, so late words of an old one never end up in a new one.
    turn: u64,
    state: State,
    series: usize,
    quick: usize,
    last_space: i64,
    /// How often this keyboard repeats a held key. Silence longer than a few of those means the key was let go.
    gap: f64,
    missing: bool,
    failed: bool,
    heard: String,
    shown: f64,
    level: Option<f64>,
    typed: Vec<Vec<u8>>,
    released_at: i64,
    sent_at: i64,
    due: Option<i64>,
    waits_since: i64,
    notice: Option<(String, i64)>,
    live: Live,
}

impl Voice {
    pub fn new(helper: Option<PathBuf>) -> Self {
        Voice { helper, ..Voice::default() }
    }

    pub fn output(&self) -> Option<RawFd> {
        self.child.as_ref()?.stdout.as_ref().map(AsRawFd::as_raw_fd)
    }

    /// When it next wants to be called without anything happening.
    pub fn due(&self, now: i64) -> Option<i64> {
        let notice = self.notice.as_ref().map(|(_, until)| *until);
        let frame = matches!(self.state, State::Recording | State::Finishing | State::Painting | State::Sending).then_some(now + FRAME_MS);
        [self.due, notice, frame, self.live_due(now)].into_iter().flatten().min()
    }

    /// Returns true when the key was used for voice and must not reach Codex now.
    pub fn handle(&mut self, key: &[u8], skin: &mut Skin, now: i64, send: &mut Vec<u8>) -> bool {
        if self.helper.is_none() {
            return false;
        }
        if self.live.on
            && let Some(used) = self.live_key(key, skin, now)
        {
            return used;
        }
        let spaces = keys::spaces(key);
        let focused = skin.composer.is_some_and(|composer| composer.focused);
        // After a failure, wait for space to be let go before listening again.
        if self.failed && spaces.is_some() && now - self.last_space < 400 {
            self.last_space = now;
            return true;
        }
        self.failed = false;
        if matches!(self.state, State::Recording | State::Finishing) {
            if keys::is_report(key) {
                return false;
            }
            if spaces.is_some() {
                let gap = now - std::mem::replace(&mut self.last_space, now);
                if self.state == State::Recording {
                    self.gap = self.gap * 0.7 + gap as f64 * 0.3;
                } else if gap >= REPEAT_MS.end {
                    // The key was let go before, so this space is one you typed.
                    self.typed.push(key.to_vec());
                }
                return true;
            }
            if keys::has_suspend(key) {
                self.stop(now);
                self.settle(skin);
                return false;
            }
            if keys::is_escape(key) && focused {
                self.stop(now);
                self.settle(skin);
                return true;
            }
            self.stop(now);
            let released = keys::is_space_release(key);
            // With a question from Codex on screen, keys belong to that question.
            if !released && !focused {
                return false;
            }
            if !released {
                self.typed.push(key.to_vec());
            }
            return true;
        }
        if self.state == State::Painting {
            self.settle(skin);
        }
        let Some(count) = spaces.filter(|_| focused) else {
            if !keys::is_report(key) {
                (self.series, self.quick) = (0, 0);
            }
            return false;
        };
        if !self.missing {
            self.launch();
        }
        let gap = now - self.last_space;
        self.series = if gap < SERIES_MS { self.series + count } else { count };
        // Reads are counted, not spaces: a snippet can bring many at once, a held key never does.
        self.quick = match gap {
            _ if gap < REPEAT_MS.start => self.quick,
            _ if REPEAT_MS.contains(&gap) => self.quick + 1,
            _ => 0,
        };
        self.last_space = now;
        if self.quick < QUICK_REPEATS || self.state != State::Idle || self.child.is_none() {
            return false;
        }
        let typed_spaces = self.series - count;
        self.reset();
        (self.series, self.quick, self.gap) = (0, 0, gap as f64);
        send.extend(std::iter::repeat_n(0x7f, typed_spaces));
        self.state = State::Recording;
        self.turn += 1;
        self.tell(&format!("start {}", self.turn));
        true
    }

    fn reset(&mut self) {
        self.heard.clear();
        self.typed.clear();
        self.shown = 0.0;
        self.level = None;
        self.due = None;
    }

    fn launch(&mut self) {
        if self.child.is_some() {
            return;
        }
        let Some(helper) = &self.helper else { return };
        let mut command = Command::new(helper);
        if let Some(file) = std::env::var_os("MOONSTONE_AUDIO_FILE") {
            command.arg("--file").arg(file);
        }
        self.child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok();
        self.missing = self.child.is_none();
        if let Some(fd) = self.output() {
            let _ = pty::set_nonblocking(fd);
        }
    }

    fn tell(&mut self, word: &str) {
        if let Some(input) = self.child.as_mut().and_then(|child| child.stdin.as_mut()) {
            let _ = input.write_all(format!("{word}\n").as_bytes());
        }
    }

    /// Reads what the speech helper has to say.
    pub fn listen(&mut self, skin: &mut Skin, now: i64, send: &mut Vec<u8>) {
        let Some(fd) = self.output() else { return };
        let mut buffer = [0; 4096];
        loop {
            match pty::read(fd, &mut buffer) {
                Ok(Some(size)) => self.lines.extend_from_slice(&buffer[..size]),
                Ok(None) => break,
                Err(_) => {
                    if let Some(mut child) = self.child.take() {
                        let _ = child.wait();
                    }
                    self.missing = true;
                    self.fail("voice helper stopped", skin, now, send);
                    if self.live.on {
                        self.leave(skin);
                        self.note("The voice helper stopped", now);
                    }
                    break;
                }
            }
        }
        while let Some(end) = self.lines.iter().position(|&byte| byte == b'\n') {
            let line: Vec<u8> = self.lines.drain(..=end).collect();
            if let Ok(message) = serde_json::from_slice::<serde_json::Value>(&line) {
                self.receive(&message, skin, now, send);
            }
        }
    }

    fn receive(&mut self, message: &serde_json::Value, skin: &mut Skin, now: i64, send: &mut Vec<u8>) {
        if !matches!(self.state, State::Recording | State::Finishing) || message["turn"].as_u64() != Some(self.turn) {
            return;
        }
        let text = message["text"].as_str().unwrap_or_default();
        match message["type"].as_str() {
            Some("level") => self.level = Some(message["level"].as_f64().unwrap_or(0.0).max(self.level.unwrap_or(0.0) * 0.7)),
            Some("live") => self.heard = clean(text),
            Some("done") => {
                if !text.is_empty() {
                    self.heard = clean(text);
                }
                self.commit(skin, now, send);
            }
            Some("error") => self.fail(text, skin, now, send),
            _ => {}
        }
    }

    pub fn tick(&mut self, skin: &mut Skin, now: i64, send: &mut Vec<u8>) {
        if self.notice.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.notice = None;
        }
        let quiet = (self.gap * 3.5).clamp(150.0, 400.0) as i64;
        match self.state {
            State::Recording if !self.live.on && now - self.last_space > quiet => self.stop(now),
            State::Finishing if now - self.released_at > FINAL_WAIT_MS => {
                if self.heard.is_empty() {
                    self.notice = Some(("No words arrived, please try again".into(), now + NOTICE_MS));
                }
                self.commit(skin, now, send);
            }
            State::Waiting if self.due.is_some_and(|due| now >= due) => self.commit(skin, now, send),
            State::Painting if now - self.sent_at > PAINT_MS => {
                self.settle(skin);
                if self.live.sends {
                    self.state = State::Sending;
                }
            }
            _ if self.live.on => self.converse(skin, now, send),
            _ => {}
        }
        self.show(skin, now);
    }

    fn stop(&mut self, now: i64) {
        if self.state == State::Recording {
            self.state = State::Finishing;
            self.released_at = now;
            self.tell("stop");
        }
    }

    fn commit(&mut self, skin: &mut Skin, now: i64, send: &mut Vec<u8>) {
        // On every way out the microphone goes off first.
        self.stop(now);
        let focused = skin.composer.is_some_and(|composer| composer.focused);
        if self.live.sends && live::is_goodbye(&self.heard) {
            self.leave(skin);
            return self.note("Goodbye. /talk starts again", now);
        }
        if !focused {
            self.live.sends = false;
            // An Enter meant for the message must never answer a question from Codex.
            self.typed.clear();
        }
        if !self.heard.is_empty() && !focused {
            if self.state != State::Waiting {
                self.waits_since = now;
            } else if now - self.waits_since > PATIENCE_MS {
                return self.settle(skin);
            }
            self.state = State::Waiting;
            self.due = Some(now + RETRY_MS);
            return;
        }
        if !self.heard.is_empty() {
            let words = if self.live.sends { live::as_message(&self.heard) } else { skin.spaced(&self.heard) };
            keys::paste(&words, send);
            self.live.sent = Some(skin.anchor());
        }
        // Keys pressed before the words were final follow them, in order.
        let typed = std::mem::take(&mut self.typed);
        for key in &typed {
            send.extend_from_slice(key);
        }
        if self.heard.is_empty() || !typed.is_empty() {
            return self.settle(skin);
        }
        self.state = State::Painting;
        self.sent_at = now;
        skin.speech = Some(Speech { text: self.heard.clone(), sent: Some(skin.anchor()), ..Speech::default() });
    }

    fn settle(&mut self, skin: &mut Skin) {
        self.state = if self.live.on { State::Resting } else { State::Idle };
        self.reset();
        skin.speech = None;
        skin.note = None;
    }

    fn fail(&mut self, reason: &str, skin: &mut Skin, now: i64, send: &mut Vec<u8>) {
        if !matches!(self.state, State::Recording | State::Finishing) {
            return;
        }
        self.failed = true;
        self.live = Live::default();
        self.notice = Some((format!("Voice unavailable: {reason}"), now + NOTICE_MS));
        self.commit(skin, now, send);
    }

    fn show(&mut self, skin: &mut Skin, now: i64) {
        skin.painter.motion.hearing = self.level.filter(|_| self.state == State::Recording);
        let count = self.heard.chars().count();
        match self.state {
            State::Painting => {
                if let Some(speech) = &mut skin.speech {
                    speech.lit = ((now - self.sent_at) as f64 / PAINT_MS as f64).min(1.0);
                }
            }
            State::Recording | State::Finishing => {
                // Words arrive in bursts. Let them flow in at the pace of speech instead.
                let recording = self.state == State::Recording;
                let left = (count as f64 - self.shown).max(0.0);
                let step = if recording { (left * 0.045).max(left.min(0.3)) } else { left * 0.3 + 0.5 };
                self.shown = (self.shown + step).min(count as f64);
                let level = self.level.filter(|_| recording);
                skin.speech = Some(Speech {
                    text: self.heard.chars().take(self.shown as usize).collect(),
                    wave: level.map(|level| BARS[((level * BARS.len() as f64) as usize).min(BARS.len() - 1)]),
                    ..Speech::default()
                });
            }
            _ => skin.speech = None,
        }
        let notice = self.notice.as_ref().map(|(text, _)| text.clone());
        skin.note = match self.state {
            // Nothing covers the sign that the microphone is open.
            State::Recording if self.live.on => Some(self.live_label().into()),
            _ if self.live.on => notice.or_else(|| Some(self.live_label().into())),
            State::Recording if self.level.is_none() => Some("keep holding…".into()),
            State::Recording => Some("● listening".into()),
            State::Finishing => Some("transcribing…".into()),
            _ => notice,
        };
    }

    pub fn close(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn clean(text: &str) -> String {
    text.split(|ch: char| ch.is_control() || ch == ' ').filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::Composer;
    use serde_json::json;

    struct Desk {
        voice: Voice,
        skin: Skin,
        now: i64,
        sent: Vec<u8>,
    }

    impl Desk {
        fn new() -> Self {
            let mut skin = Skin::new(80, 24, "");
            skin.composer = Some(Composer { start: 20, mark: 21, end: 22, left: 0, width: 80, focused: true, cursor_x: 2 });
            // Says back every word it is told.
            Desk { voice: Voice::new(Some("/bin/cat".into())), skin, now: 1_000_000, sent: Vec::new() }
        }

        /// Presses a key after a while and tells whether it was used for voice.
        fn key(&mut self, after: i64, key: &[u8]) -> bool {
            self.now += after;
            self.voice.handle(key, &mut self.skin, self.now, &mut self.sent)
        }

        fn wait(&mut self, ms: i64) {
            for _ in 0..ms / 50 {
                self.now += 50;
                self.voice.tick(&mut self.skin, self.now, &mut self.sent);
            }
        }

        fn hear(&mut self, turn: u64, kind: &str, text: &str) {
            self.voice.receive(&json!({"type": kind, "text": text, "turn": turn}), &mut self.skin, self.now, &mut self.sent);
        }

        fn hold(&mut self) {
            for gap in [2000, 400, 40, 40, 40, 40] {
                self.key(gap, b" ");
            }
            assert!(self.voice.state == State::Recording);
            self.sent.clear();
        }

        fn told(&mut self) -> String {
            let mut text = String::new();
            let mut buffer = [0; 256];
            std::thread::sleep(std::time::Duration::from_millis(60));
            while let Ok(Some(size)) = pty::read(self.voice.output().unwrap(), &mut buffer) {
                text += std::str::from_utf8(&buffer[..size]).unwrap();
            }
            text.replace('\n', ", ")
        }
    }

    impl Drop for Desk {
        fn drop(&mut self) {
            self.voice.close();
        }
    }

    const PASTED: &str = "\x1b[200~hello world\x1b[201~";

    #[test]
    fn typing_goes_on_after_the_words() {
        let mut desk = Desk::new();
        desk.hold();
        desk.wait(500);
        assert!(desk.voice.state == State::Finishing);
        for key in ["a", "n", "d", " ", "g", "o", "\r"] {
            assert!(desk.key(140, key.as_bytes()));
        }
        desk.hear(1, "done", "hello world");
        assert_eq!(String::from_utf8_lossy(&desk.sent), format!("{PASTED}and go\r"));
        assert_eq!(desk.told(), "start 1, stop, ");
    }

    #[test]
    fn escape_cancels_in_every_terminal() {
        for escape in [&b"\x1b"[..], b"\x1b[27u", b"\x1b[27;1:1u"] {
            let mut desk = Desk::new();
            desk.hold();
            desk.hear(1, "live", "delete everything");
            assert!(desk.key(100, escape));
            desk.hear(1, "done", "delete everything");
            assert!(desk.sent.is_empty() && desk.voice.state == State::Idle);
            assert_eq!(desk.told(), "start 1, stop, ");
        }
    }

    #[test]
    fn an_old_recording_cannot_end_a_new_one() {
        let mut desk = Desk::new();
        desk.hold();
        desk.key(100, b"\x1b");
        desk.hold();
        desk.hear(1, "done", "first try");
        assert!(desk.voice.state == State::Recording && desk.sent.is_empty());
        desk.wait(500);
        desk.hear(2, "done", "hello world");
        assert_eq!(String::from_utf8_lossy(&desk.sent), PASTED);
        assert_eq!(desk.told(), "start 1, stop, start 2, stop, ");
    }

    #[test]
    fn the_microphone_never_stays_open() {
        for end in ["done", "error"] {
            let mut desk = Desk::new();
            desk.hold();
            desk.hear(1, end, "");
            assert!(desk.voice.state == State::Idle);
            assert_eq!(desk.told(), "start 1, stop, ", "{end}");
        }
        let mut desk = Desk::new();
        desk.hold();
        desk.wait(4500);
        assert!(desk.voice.state == State::Idle);
        assert!(desk.skin.note.as_ref().is_some_and(|note| note.contains("try again")));
        assert_eq!(desk.told(), "start 1, stop, ");
    }

    #[test]
    fn enter_never_answers_a_question() {
        for (kind, text) in [("done", ""), ("done", "hello world"), ("error", ""), ("live", "")] {
            let mut desk = Desk::new();
            desk.hold();
            desk.wait(500);
            assert!(desk.key(140, b"\r"));
            // Now Codex asks for permission, and the question takes the place of the box.
            let composer = desk.skin.composer.take();
            desk.hear(1, kind, text);
            desk.wait(4000);
            assert!(desk.sent.is_empty(), "{kind} {text}: {:?}", String::from_utf8_lossy(&desk.sent));
            desk.skin.composer = composer;
            desk.wait(1000);
            assert_eq!(String::from_utf8_lossy(&desk.sent), if text.is_empty() { "" } else { PASTED });
        }
    }

    #[test]
    fn pausing_ends_a_recording() {
        let mut desk = Desk::new();
        desk.hold();
        assert!(!desk.key(100, b"\x1a"));
        assert!(desk.voice.state == State::Idle);
        assert_eq!(desk.told(), "start 1, stop, ");
    }

    #[test]
    fn programs_that_type_are_not_a_held_key() {
        let mut desk = Desk::new();
        assert!(!desk.key(2000, b"    "));
        assert!(!desk.key(1, b"    "));
        for _ in 0..20 {
            assert!(!desk.key(1, b" "));
        }
        // A person: one space after each word.
        for key in ["a", " ", "b", " ", " ", "c", " "] {
            assert!(!desk.key(90, key.as_bytes()));
        }
        assert!(desk.voice.state == State::Idle && desk.sent.is_empty());
    }

    /// A conversation where it is your turn, with the microphone open.
    fn live() -> Desk {
        let mut desk = Desk::new();
        assert!(desk.voice.begin(&mut desk.skin, desk.now));
        desk.wait(2000);
        assert!(desk.voice.state == State::Resting, "not before the room is free");
        desk.voice.enter(Room::Free, desk.now);
        desk.wait(1000);
        assert!(desk.voice.state == State::Recording);
        desk
    }

    const SENT: &str = "\x1b[200~hello world \x1b[201~";

    #[test]
    fn a_conversation_goes_round() {
        let mut desk = live();
        for words in ["hello", "hello world"] {
            desk.hear(1, "live", words);
            desk.wait(1200);
            assert!(desk.voice.state == State::Recording, "a short pause ends nothing");
        }
        desk.wait(400);
        desk.hear(1, "done", "hello world");
        desk.wait(1000);
        assert_eq!(String::from_utf8_lossy(&desk.sent), SENT, "no Enter before Codex has the words");
        desk.skin.composer.as_mut().unwrap().start = 19;
        desk.wait(100);
        assert_eq!(String::from_utf8_lossy(&desk.sent), format!("{SENT}\r"));
        // The box is empty again, but the answer has not begun.
        desk.wait(2000);
        desk.voice.enter(Room::Busy, desk.now);
        desk.wait(60_000);
        desk.voice.answered();
        desk.voice.enter(Room::Speaking, desk.now);
        desk.wait(20_000);
        assert_eq!(desk.told(), "start 1, stop, ", "closed while it works and speaks");
        desk.voice.enter(Room::Free, desk.now);
        desk.wait(1000);
        assert_eq!(desk.told(), "start 2, ");
    }

    #[test]
    fn a_conversation_always_closes_the_microphone() {
        for key in [&b"\x1b"[..], b"\x03", b"\x1b[27u"] {
            let mut desk = live();
            desk.hear(1, "live", "delete everything");
            assert!(desk.key(10, key) && !desk.voice.is_live() && desk.voice.state == State::Idle);
            desk.wait(10_000);
            assert!(desk.sent.is_empty());
            assert_eq!(desk.told(), "start 1, stop, ");
        }
        // Typing takes over. What was said stays in the box, in front of it, and is not sent.
        let mut desk = live();
        desk.hear(1, "live", "hello world");
        assert!(desk.key(10, b"x") && !desk.voice.is_live());
        desk.hear(1, "done", "hello world");
        desk.wait(10_000);
        assert_eq!(String::from_utf8_lossy(&desk.sent), format!("{PASTED}x"));
        assert_eq!(desk.told(), "start 1, stop, ");
        // Another window, a voice or work that begins by itself.
        for room in [Room::Taken, Room::Busy, Room::Speaking] {
            let mut desk = live();
            desk.hear(1, "live", "hello world");
            desk.voice.enter(room, desk.now);
            desk.hear(1, "done", "hello world");
            desk.wait(10_000);
            assert_eq!(String::from_utf8_lossy(&desk.sent), PASTED);
            assert_eq!(desk.told(), "start 1, stop, ");
        }
        // Nobody is there.
        let mut desk = live();
        desk.wait(46_000);
        assert!(!desk.voice.is_live() && desk.sent.is_empty());
        assert_eq!(desk.told(), "start 1, stop, ");
        // The helper fails.
        let mut desk = live();
        desk.hear(1, "error", "no microphone");
        desk.wait(10_000);
        assert!(!desk.voice.is_live() && desk.sent.is_empty());
        assert_eq!(desk.told(), "start 1, stop, ");
    }

    #[test]
    fn a_conversation_never_answers_a_question() {
        // The question opens while the last words are still on their way, or right before the Enter.
        for early in [true, false] {
            let mut desk = live();
            desk.hear(1, "live", "yes");
            desk.key(10, b"\r");
            let composer = desk.skin.composer;
            if early {
                desk.skin.composer = None;
            }
            desk.hear(1, "done", "hello world");
            desk.skin.composer = None;
            desk.wait(5000);
            assert!(!desk.sent.contains(&b'\r'), "{early}");
            desk.skin.composer = composer;
            desk.skin.composer.as_mut().unwrap().start = 19;
            desk.wait(5000);
            assert!(!desk.sent.contains(&b'\r'), "{early}");
        }
        // Codex began to work by itself, so a question can come at any moment.
        let mut desk = live();
        desk.hear(1, "live", "yes");
        desk.key(10, b"\r");
        desk.hear(1, "done", "hello world");
        desk.skin.painter.motion.work(Some(true));
        desk.skin.composer.as_mut().unwrap().start = 19;
        desk.wait(5000);
        assert_eq!(String::from_utf8_lossy(&desk.sent), SENT);
        assert!(!desk.voice.is_live());
    }

    #[test]
    fn words_never_become_a_command() {
        assert_eq!(live::as_message("!rm it"), "rm it ");
        assert_eq!(live::as_message("/ quit now"), "quit now ");
        for (text, ends) in [("Goodbye.", true), ("Good bye, Rock!", true), ("Stop listening", true), ("Say goodbye to the old code", false), ("", false)] {
            assert_eq!(live::is_goodbye(text), ends, "{text}");
        }
        let mut desk = live();
        desk.hear(1, "live", "Goodbye.");
        desk.key(10, b"\r");
        desk.hear(1, "done", "Goodbye.");
        assert!(desk.sent.is_empty() && !desk.voice.is_live());
    }

    #[test]
    fn space_interrupts_the_voice() {
        let mut desk = live();
        desk.voice.enter(Room::Speaking, desk.now);
        desk.hear(1, "done", "");
        assert!(desk.key(100, b" ") && desk.voice.is_live(), "it is quiet now and listens");
        desk.voice.enter(Room::Speaking, desk.now);
        assert!(desk.key(100, b"\x1b") && !desk.voice.is_live());
    }

    #[test]
    fn typing_ends_a_conversation_at_any_moment() {
        // While Codex works or something of yours is in the box. The key still does what it always does.
        for room in [Room::Busy, Room::Taken, Room::Free] {
            for key in [&b"\x1b"[..], b"\x03", b"x", b" "] {
                let mut desk = live();
                desk.voice.enter(Room::Busy, desk.now);
                desk.hear(1, "done", "");
                desk.voice.enter(room, desk.now);
                assert!(!desk.key(10, b"\x1b[27;1:3u") && !desk.key(10, b"\r") && desk.voice.is_live(), "{room:?}");
                assert!(!desk.key(10, key) && !desk.voice.is_live(), "{room:?} {key:?}");
                desk.voice.enter(Room::Free, desk.now);
                desk.wait(60_000);
                assert_eq!(desk.told(), "start 1, stop, ");
            }
        }
        // A paste right after the pause is not sent along.
        let mut desk = live();
        desk.hear(1, "live", "hello world");
        desk.wait(1500);
        assert!(desk.voice.state == State::Finishing);
        desk.voice.take_over(&mut desk.skin, desk.now);
        desk.hear(1, "done", "hello world");
        desk.skin.composer.as_mut().unwrap().start = 19;
        desk.wait(5000);
        assert_eq!(String::from_utf8_lossy(&desk.sent), PASTED);
    }

    #[test]
    fn a_question_gets_all_keys() {
        // It is read out, or it opened while the words were on their way.
        for waiting in [true, false] {
            let mut desk = live();
            if waiting {
                desk.hear(1, "live", "hello world");
            }
            desk.key(10, b"\r");
            desk.skin.composer = None;
            desk.hear(1, "done", "");
            desk.voice.enter(Room::Speaking, desk.now);
            for key in [&b"\x1b"[..], b"\r", b"y", b" ", b"\x03"] {
                assert!(!desk.key(200, key), "{waiting} {key:?}");
            }
            // It stays open for hours. Nothing keeps asking.
            desk.wait(70_000);
            assert!(desk.voice.due(desk.now).is_none() && !desk.sent.contains(&b'\r'));
        }
    }

    #[test]
    fn the_open_microphone_is_never_hidden() {
        let mut desk = live();
        desk.voice.note("cleared", desk.now);
        desk.wait(100);
        assert!(desk.skin.note.as_ref().is_some_and(|note| note.starts_with('●')));
        // The helper ends while nobody speaks.
        let mut desk = live();
        desk.voice.enter(Room::Busy, desk.now);
        desk.hear(1, "done", "");
        let _ = desk.voice.child.as_mut().unwrap().kill();
        std::thread::sleep(std::time::Duration::from_millis(60));
        desk.voice.listen(&mut desk.skin, desk.now, &mut desk.sent);
        assert!(!desk.voice.is_live() && desk.voice.child.is_none());
        desk.voice.enter(Room::Free, desk.now);
        desk.wait(5000);
        assert!(desk.voice.due(desk.now).is_none());
    }
}
