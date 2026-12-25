//! Hold space to talk. Speech is drawn in gray over the input box and reaches Codex once, as a single paste on release.

use std::io::Write;
use std::os::fd::{AsRawFd, RawFd};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use crate::skin::{Skin, Speech};
use crate::{keys, pty};

/// A held key repeats this fast. Anything faster comes from a program that types.
const REPEAT_MS: std::ops::Range<i64> = 5..130;
const SERIES_MS: i64 = 900;
const QUICK_REPEATS: usize = 3;
pub const FRAME_MS: i64 = 16;
const PAINT_MS: i64 = 240;
const FINAL_WAIT_MS: i64 = 3000;
const RETRY_MS: i64 = 200;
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
    notice: Option<(String, i64)>,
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
        let frame = matches!(self.state, State::Recording | State::Finishing | State::Painting).then_some(now + FRAME_MS);
        [self.due, notice, frame].into_iter().flatten().min()
    }

    /// Returns true when the key was used for voice and must not reach Codex now.
    pub fn handle(&mut self, key: &[u8], skin: &mut Skin, now: i64, send: &mut Vec<u8>) -> bool {
        if self.helper.is_none() {
            return false;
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
            State::Recording if now - self.last_space > quiet => self.stop(now),
            State::Finishing if now - self.released_at > FINAL_WAIT_MS => {
                if self.heard.is_empty() {
                    self.notice = Some(("No words arrived, please try again".into(), now + NOTICE_MS));
                }
                self.commit(skin, now, send);
            }
            State::Waiting if self.due.is_some_and(|due| now >= due) => self.commit(skin, now, send),
            State::Painting if now - self.sent_at > PAINT_MS => self.settle(skin),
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
        if !focused {
            // An Enter meant for the message must never answer a question from Codex.
            self.typed.clear();
        }
        if !self.heard.is_empty() && !focused {
            self.state = State::Waiting;
            self.due = Some(now + RETRY_MS);
            return;
        }
        if !self.heard.is_empty() {
            keys::paste(&skin.spaced(&self.heard), send);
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
        self.state = State::Idle;
        self.reset();
        skin.speech = None;
        skin.note = None;
    }

    fn fail(&mut self, reason: &str, skin: &mut Skin, now: i64, send: &mut Vec<u8>) {
        if !matches!(self.state, State::Recording | State::Finishing) {
            return;
        }
        self.failed = true;
        self.notice = Some((format!("Voice unavailable: {reason}"), now + NOTICE_MS));
        self.commit(skin, now, send);
    }

    fn show(&mut self, skin: &mut Skin, now: i64) {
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
        skin.note = match self.state {
            State::Recording if self.level.is_none() => Some("keep holding…".into()),
            State::Recording => Some("● listening".into()),
            State::Finishing => Some("transcribing…".into()),
            _ => self.notice.as_ref().map(|(text, _)| text.clone()),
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
}
