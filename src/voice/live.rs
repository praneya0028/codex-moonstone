//! A conversation without hands. It listens until you pause, sends what you said, waits for the answer and for the voice that reads it,
//! and listens again. The microphone is only open when nothing else goes on: never while Codex works, while the voice speaks, while a
//! question is open or while you are in another window.

use super::*;

/// You are done when no new word came for this long. Where it is never quiet, it takes the second time.
const PAUSE_MS: i64 = 1400;
const LOUD_PAUSE_MS: i64 = 3500;
const LOUD: f64 = 0.15;
/// Without a word for this long the microphone goes off.
const NOBODY_MS: i64 = 45_000;
/// The last sound of the voice fades first.
const BREATH_MS: i64 = 400;
/// Codex needs a moment to start with what it got.
const START_MS: i64 = 4000;
const TAKEN_MS: i64 = 3000;
const OVER: &str = "Live talk is off";

/// What goes on around the conversation.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Room {
    #[default]
    Busy,
    Speaking,
    /// Another window, a question, or something of yours in the box.
    Taken,
    Free,
}

#[derive(Default)]
pub(super) struct Live {
    pub on: bool,
    pub room: Room,
    free_since: Option<i64>,
    listens_since: i64,
    /// The words so far, and when the last new one came.
    words: String,
    word_at: i64,
    /// These words go to Codex without a key.
    pub sends: bool,
    /// Where the cursor was before Codex got them.
    pub sent: Option<Anchor>,
    /// Until when the answer has to begin.
    waits_until: i64,
}

impl Voice {
    pub fn is_live(&self) -> bool {
        self.live.on
    }

    /// Starts the conversation. Returns false when this computer has nothing to listen with.
    pub fn begin(&mut self, skin: &mut Skin, now: i64) -> bool {
        if !self.missing {
            self.launch();
        }
        if self.child.is_none() {
            self.note("Live talk needs macOS 26 and the voice helper", now);
            return false;
        }
        self.leave(skin);
        self.notice = None;
        self.live.on = true;
        self.state = State::Resting;
        true
    }

    /// Ends it and closes the microphone. Words that were not sent yet are gone, or stay in the box when they are there already.
    pub fn leave(&mut self, skin: &mut Skin) {
        self.stop(0);
        self.live = Live::default();
        self.settle(skin);
    }

    pub fn note(&mut self, text: &str, now: i64) {
        self.notice = Some((text.into(), now + NOTICE_MS));
    }

    /// Takes a note away that has done its work.
    pub fn forget(&mut self, text: &str) {
        self.notice.take_if(|(shown, _)| shown == text);
    }

    /// The answer is there.
    pub fn answered(&mut self) {
        self.live.waits_until = 0;
    }

    pub fn enter(&mut self, room: Room, now: i64) {
        self.live.room = room;
        if room != Room::Free {
            self.live.free_since = None;
            if self.live.on && self.state == State::Recording {
                // Something else begins. What you said so far waits in the box and is not sent.
                self.live.sends = false;
                self.stop(now);
            }
        }
    }

    pub(super) fn live_due(&self, now: i64) -> Option<i64> {
        let rests = self.live.on && self.state == State::Resting && self.live.room == Room::Free;
        rests.then(|| self.live.waits_until.max(self.live.free_since.map_or(now, |since| since + BREATH_MS)))
    }

    /// Keys during the conversation. Returns nothing when the key goes its usual way.
    pub(super) fn live_key(&mut self, key: &[u8], skin: &mut Skin, now: i64) -> Option<bool> {
        let focused = skin.composer.is_some_and(|composer| composer.focused);
        // With a question from Codex on screen every key belongs to that question.
        if keys::is_quiet(key) || !focused {
            return Some(false);
        }
        let ends = keys::is_escape(key) || keys::is_interrupt(key);
        if self.state == State::Resting {
            let speaks = self.live.room == Room::Speaking;
            if speaks && keys::spaces(key).is_some() {
                return Some(true);
            }
            // What waits in the box may be sent by hand.
            if !keys::is_enter(key) {
                self.leave(skin);
                self.note(OVER, now);
            }
            // It was speaking until this key. Otherwise the key also does what it always does.
            return Some(speaks && ends);
        }
        if ends {
            self.leave(skin);
            self.note(OVER, now);
            return Some(true);
        }
        if keys::is_enter(key) {
            if self.state == State::Recording {
                self.live.sends = true;
                self.stop(now);
            }
            return Some(true);
        }
        self.take_over(skin, now);
        self.last_space = now;
        None
    }

    /// You type or paste, so the conversation is over. What you said goes into the box and is not sent.
    pub fn take_over(&mut self, skin: &mut Skin, now: i64) {
        if !self.live.on {
            return;
        }
        self.live = Live::default();
        self.note(OVER, now);
        match self.state {
            State::Recording => self.stop(now),
            State::Resting | State::Sending => self.settle(skin),
            _ => {}
        }
    }

    fn listen_now(&mut self, now: i64) {
        self.reset();
        self.state = State::Recording;
        self.turn += 1;
        self.live = Live { on: true, room: Room::Free, listens_since: now, word_at: now, ..Live::default() };
        self.tell(&format!("start {}", self.turn));
    }

    pub(super) fn converse(&mut self, skin: &mut Skin, now: i64, send: &mut Vec<u8>) {
        match self.state {
            State::Resting if self.live.room == Room::Free => {
                let since = *self.live.free_since.get_or_insert(now);
                if now >= self.live.waits_until && now - since >= BREATH_MS {
                    self.listen_now(now);
                }
            }
            State::Recording => {
                if self.heard != self.live.words {
                    self.live.words.clone_from(&self.heard);
                    self.live.word_at = now;
                }
                let pause = now - self.live.word_at;
                let is_quiet = self.level.is_none_or(|level| level < LOUD);
                if self.heard.is_empty() {
                    if now - self.live.listens_since > NOBODY_MS {
                        self.leave(skin);
                        self.note("The microphone is off, nobody spoke. /talk starts again", now);
                    }
                } else if pause > LOUD_PAUSE_MS || (pause > PAUSE_MS && is_quiet) {
                    self.live.sends = true;
                    self.stop(now);
                }
            }
            State::Sending => {
                let focused = skin.composer.is_some_and(|composer| composer.focused);
                // While Codex works a question can open at any moment, and Enter would answer it.
                if !focused || skin.painter.motion.is_busy() || now - self.sent_at > TAKEN_MS {
                    self.leave(skin);
                    self.note("Your words are in the box, not sent", now);
                } else if self.live.sent != Some(skin.anchor()) {
                    send.push(b'\r');
                    self.live.sends = false;
                    self.live.waits_until = now + START_MS;
                    self.state = State::Resting;
                }
            }
            _ => {}
        }
    }

    pub(super) fn live_label(&self) -> &'static str {
        match (self.state, self.live.room) {
            (State::Recording, _) if self.level.is_none() => "● live · one moment",
            (State::Recording, _) => "● live · listening · esc ends",
            (State::Resting, Room::Busy) => "○ live · at work",
            (State::Resting, Room::Speaking) => "○ live · space interrupts · esc ends",
            (State::Resting, Room::Taken) => "○ live · on hold",
            (State::Resting, Room::Free) => "○ live",
            _ => "○ live · sending",
        }
    }
}

/// Said alone, these words end the conversation.
pub(super) fn is_goodbye(text: &str) -> bool {
    let words: Vec<String> = text.split_whitespace().map(|word| word.chars().filter(|ch| ch.is_alphabetic()).flat_map(char::to_lowercase).collect()).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    matches!(words[..], ["goodbye"] | ["goodbye", _] | ["good", "bye"] | ["good", "bye", _] | ["stop", "listening"] | ["stop", "listening", _])
}

/// A slash or an exclamation mark at the start would make a command of it. The space at the end closes every list.
pub(super) fn as_message(text: &str) -> String {
    format!("{} ", text.trim_start_matches(['/', '!', ' ']))
}
