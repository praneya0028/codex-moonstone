//! Who lives in here: the name you gave your assistant, your own first name and, if you like, a voice.
//! Nothing of this leaves your computer. It is only drawn and spoken here.

use std::ffi::CStr;
use std::io::Write;
use std::process::{Child, Command, Stdio};

const WORDS_A_MINUTE: &str = "185";
const LONGEST: usize = 170;
/// Letters of an answer that are read out in a conversation, which is less than a minute.
const LONGEST_ANSWER: usize = 600;

/// The first name in this computer's account.
pub fn first_name() -> String {
    // SAFETY: the entry belongs to the system and is only read before the next call.
    let full = unsafe {
        let entry = libc::getpwuid(libc::getuid());
        if entry.is_null() || (*entry).pw_gecos.is_null() { String::new() } else { CStr::from_ptr((*entry).pw_gecos).to_string_lossy().into_owned() }
    };
    full.split([' ', ',']).next().unwrap_or_default().to_string()
}

/// `Good evening, Ada`, or without the name when there is none.
pub fn greeting(you: &str) -> String {
    let hour = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut parts: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut parts);
        parts.tm_hour
    };
    let part = match hour {
        0..=4 => "Up late",
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    };
    if you.is_empty() { part.into() } else { format!("{part}, {you}") }
}

/// What your assistant says when it starts.
pub fn hello(you: &str, name: &str) -> String {
    format!("{}. {} is online.", greeting(you), if name.is_empty() { "Moonstone" } else { name })
}

/// It is your turn.
pub fn ready(you: &str, now: i64) -> String {
    let words = ["At your service", "Yes", "I am listening", "Go ahead"][(now / 1000 % 4) as usize];
    let end = if words == "Yes" { "?" } else { "." };
    if you.is_empty() { format!("{words}{end}") } else { format!("{words}, {you}{end}") }
}

/// An answer as it is read out: whole sentences, and not more than you want to listen to.
pub fn read_out(answer: &str) -> String {
    if answer.is_empty() {
        return "Done.".into();
    }
    let short: String = answer.chars().take(LONGEST_ANSWER).collect();
    if short.len() == answer.len() {
        return short;
    }
    let end = [". ", "! ", "? "].iter().filter_map(|end| short.rfind(end)).max().map_or(short.rfind(' ').unwrap_or(short.len()), |end| end + 1);
    format!("{} The rest is on your screen.", &short[..end])
}

/// Asks you what Codex asks, in Codex's own words when they are one question.
pub fn question(you: &str, asked: &str) -> String {
    let asked = if asked.is_empty() { "I need your decision." } else { asked };
    if you.is_empty() { asked.into() } else { format!("{you}. {asked}") }
}

/// The first sentence of an answer, short enough to listen to.
pub fn first_sentence(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    // The point after the number of a list does not end anything.
    let is_number = |i: usize| text[..i].bytes().all(|byte| byte.is_ascii_digit());
    let ends = |i: usize, ch: char| matches!(ch, '.' | '!' | '?' | ':') && text[i + ch.len_utf8()..].chars().next().is_none_or(|next| next == ' ');
    let end = text.char_indices().find(|&(i, ch)| ends(i, ch) && !is_number(i));
    let sentence = &text[..end.map_or(text.len(), |(i, ch)| i + ch.len_utf8())];
    let mut short: String = sentence.chars().take(LONGEST).collect();
    if short.len() < sentence.len() {
        short.truncate(short.rfind(' ').unwrap_or(short.len()));
    }
    short.trim_end_matches(':').to_string()
}

#[derive(Default)]
pub struct Speaker {
    pub on: bool,
    /// A conversation is going on, so it speaks whatever the setting says.
    pub live: bool,
    voice: String,
    child: Option<Child>,
}

impl Speaker {
    pub fn new(on: bool, voice: String) -> Self {
        Speaker { on, voice, ..Speaker::default() }
    }

    /// Whether it is speaking right now.
    pub fn is_talking(&mut self) -> bool {
        let running = self.child.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None)));
        if !running {
            self.child = None;
        }
        running
    }

    pub fn is_on(&self) -> bool {
        self.on || self.live
    }

    /// Says one thing. What it was saying before stops.
    pub fn say(&mut self, text: &str) {
        self.hush();
        if !self.is_on() || text.is_empty() {
            return;
        }
        let program = std::env::var("MOONSTONE_SPEAKER").unwrap_or_else(|_| "/usr/bin/say".into());
        let mut command = Command::new(program);
        if !self.voice.is_empty() {
            command.args(["-v", &self.voice]);
        }
        let run = command.args(["-r", WORDS_A_MINUTE, "-f", "-"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        if let Ok(mut child) = run {
            if let Some(mut input) = child.stdin.take() {
                // Two brackets start a command for the voice. Only words are spoken.
                let _ = input.write_all(text.replace(['[', ']'], " ").as_bytes());
            }
            self.child = Some(child);
        }
    }

    /// Quiet, at once.
    pub fn hush(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_enough_to_listen_to() {
        assert_eq!(first_sentence("All 42 tests pass. I also\nfixed v1.2 of it."), "All 42 tests pass.");
        assert_eq!(first_sentence("Use v1.2 of   it"), "Use v1.2 of it");
        assert_eq!(first_sentence("Here is the plan: first"), "Here is the plan");
        assert!(first_sentence(&"word ".repeat(80)).len() <= LONGEST);
        assert_eq!(first_sentence("1. Open the file. 2. Close it."), "1. Open the file.");
        assert_eq!(first_sentence(""), "");
        assert!(greeting("Ada").ends_with(", Ada") && !greeting("").contains(','));
    }

    #[test]
    fn answers_when_you_call() {
        assert_eq!((ready("Ada", 0), ready("Ada", 1000), ready("", 3000)), ("At your service, Ada.".into(), "Yes, Ada?".into(), "Go ahead.".into()));
    }

    #[test]
    fn reads_whole_sentences() {
        assert_eq!(read_out("All done. It works."), "All done. It works.");
        assert_eq!(read_out(""), "Done.");
        let long = read_out(&"This is a sentence. ".repeat(60));
        assert!(long.ends_with("sentence. The rest is on your screen.") && long.len() < LONGEST_ANSWER + 40);
        assert!(read_out(&"नमस्ते ".repeat(300)).ends_with("The rest is on your screen."));
    }
}
