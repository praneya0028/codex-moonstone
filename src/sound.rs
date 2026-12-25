//! A soft sound when Codex is done or needs you while you are somewhere else.

use std::process::{Command, Stdio};

use crate::pty;

/// Shorter work than this needs no sound.
const LONG_MS: i64 = 5000;
/// Without word from the terminal about its focus, only really long work gets one.
const VERY_LONG_MS: i64 = 30_000;

#[derive(Default)]
pub struct Sound {
    on: bool,
    busy_since: Option<i64>,
    asking: bool,
}

/// Something worth telling you.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum News {
    Done,
    /// Codex needs a decision.
    Asks,
}

impl Sound {
    pub fn new(on: bool) -> Self {
        Sound { on, ..Sound::default() }
    }

    /// Lets you hear it when you switch it on.
    pub fn turn(&mut self, on: bool) {
        self.on = on;
        if on {
            play("Tink");
        }
    }

    /// Looks at what Codex is doing now. `away` is unknown in terminals that do not report their focus.
    pub fn watch(&mut self, busy: bool, asking: bool, away: Option<bool>, now: i64) -> Option<News> {
        let done = if busy || asking { None } else { self.busy_since.take() };
        if busy {
            self.busy_since.get_or_insert(now);
        }
        let was_asking = std::mem::replace(&mut self.asking, asking);
        let asks = asking && !was_asking;
        let long = if away.is_some() { LONG_MS } else { VERY_LONG_MS };
        let time = done.map(|since| now - since);
        if self.on && away != Some(false) {
            if asks && away.is_some() {
                play("Tink");
            } else if time.is_some_and(|time| time >= long) {
                play("Glass");
            }
        }
        match time {
            _ if asks => Some(News::Asks),
            Some(time) if time >= LONG_MS => Some(News::Done),
            _ => None,
        }
    }
}

fn play(name: &str) {
    let player = std::env::var("MOONSTONE_PLAYER").unwrap_or_else(|_| "/usr/bin/afplay".into());
    let run = Command::new(player).args(["-v", "0.5"]).arg(format!("/System/Library/Sounds/{name}.aiff")).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    match run {
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        // Elsewhere the terminal has its own bell.
        Err(_) => drop(pty::write(1, b"\x07")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_every_question_once_and_the_end_once() {
        let mut sound = Sound::new(false);
        // Busy, asking and the time in seconds.
        let news: Vec<_> = [(true, false, 0), (true, true, 3), (true, true, 4), (true, false, 5), (true, true, 6), (true, false, 7), (false, false, 30), (false, false, 31)]
            .into_iter()
            .map(|(busy, asking, seconds)| sound.watch(busy, asking, None, seconds * 1000))
            .collect();
        assert_eq!(news, [None, Some(News::Asks), None, None, Some(News::Asks), None, Some(News::Done), None]);
    }
}
