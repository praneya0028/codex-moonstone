//! Up shows earlier prompts even when something is in the input box. The draft comes back on the way down.

use crate::keys;
use crate::skin::Skin;

const CLEAR_LINE: &[u8] = b"\x05\x15";
/// A wheel that pretends to be arrow keys is faster than any finger.
const WHEEL_MS: i64 = 25;
const DRAWN_MS: i64 = 400;
const SENT_MS: i64 = 1000;

#[derive(Default)]
pub struct Recall {
    draft: String,
    browsing: bool,
    typed_at: i64,
    typed_frame: u64,
    sent_at: i64,
    arrow_at: i64,
    pub due: Option<i64>,
}

impl Recall {
    /// Runs just before a key goes to Codex. The key itself is always passed on unchanged.
    pub fn before(&mut self, key: &[u8], skin: &Skin, now: i64, send: &mut Vec<u8>) {
        if keys::is_quiet(key) {
            return;
        }
        let up = keys::is_arrow(key, b'A');
        if !up && !(self.browsing && keys::is_arrow(key, b'B')) {
            // The draft is about to come back. Put it in now, so typing continues it. Enter must not send it by surprise.
            if self.browsing && !self.draft.is_empty() && skin.typed().as_deref() == Some("") {
                if key == b"\r" {
                    return;
                }
                self.restore(skin, send);
            }
            self.browsing = false;
            self.typed_at = now;
            self.typed_frame = skin.frames;
            if key == b"\r" {
                self.sent_at = now;
            }
            return;
        }
        if up && !self.browsing {
            let wheel = keys::count(key) > 1 || now - self.arrow_at < WHEEL_MS;
            self.arrow_at = now;
            // Until Codex has drawn the last letters, they are not known here and Codex gets the key as it is.
            let drawn = skin.frames > self.typed_frame || now - self.typed_at > DRAWN_MS;
            let Some(line) = skin.typed().filter(|_| drawn && !wheel) else { return };
            // Right after Enter the sent message can still be on screen. That is not a draft.
            let just_sent = self.typed_at == self.sent_at && now - self.sent_at < SENT_MS;
            self.draft = if just_sent { String::new() } else { line.trim().to_string() };
            if !line.is_empty() {
                send.extend_from_slice(CLEAR_LINE);
            }
            self.browsing = true;
        }
        self.due = Some(now + if up { 700 } else { 120 });
    }

    /// An empty box after an arrow key means history has run out, so the draft belongs there again.
    pub fn restore(&mut self, skin: &Skin, send: &mut Vec<u8>) {
        self.due = None;
        if self.browsing && !self.draft.is_empty() && skin.typed().as_deref() == Some("") {
            self.browsing = false;
            keys::paste(&self.draft, send);
        }
    }
}
