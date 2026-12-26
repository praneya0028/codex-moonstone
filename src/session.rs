//! Reads along in the file where Codex itself writes down everything it does, so a step can be shown whole. It only ever reads, and only the
//! part since your last message. Whatever is not certain is left out: then the chat simply stays the way Codex draws it.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::launch::home;

/// How far back the last message is looked for in a long file.
const TAIL: u64 = 4 << 20;
const MOST_READ: usize = 8 << 20;
/// Letters that decide whether two messages are the same.
const ENOUGH: usize = 40;
/// Codex can have begun to write a little before we know of the message.
const EARLY_MS: i64 = 3000;
const AGAIN_MS: i64 = 250;
const SURE_MS: u64 = 120;
const GIVE_UP_MS: i64 = 20_000;
const MOST_LINES: usize = 4000;
const LONGEST_LINE: usize = 2000;
const MOST_STEPS: usize = 2000;
const COMMAND: &str = "exec_command";
const PATCH: &str = "apply_patch";
const LONGEST_INPUT: usize = 300;
/// Turns that can still be opened, and the letters all of them have together.
const MOST_TURNS: usize = 30;
const MOST_LETTERS: usize = 24 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The number of the line before and after.
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Command {
        line: String,
        output: Vec<String>,
        code: Option<i64>,
    },
    /// Only reads, lists or searches.
    Look {
        line: String,
        output: Vec<String>,
    },
    /// One file. Without a row in between, two rows with nothing in common follow each other.
    Change {
        verb: &'static str,
        file: String,
        rows: Vec<Row>,
    },
    Tool {
        name: String,
        input: String,
        output: Vec<String>,
        is_bad: bool,
    },
    Thought(String),
    Words(String),
    Plan(Vec<(String, bool, bool)>),
    Other {
        name: String,
        about: String,
    },
}

#[derive(Clone, Debug)]
pub struct Step {
    pub id: usize,
    pub kind: Kind,
    pub took: Option<Duration>,
    /// When it arrived here.
    pub seen: i64,
}

/// Something that has begun and has no result yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Going {
    call: String,
    /// The tool as Codex calls it, and what it was given.
    name: String,
    input: String,
    pub what: String,
    pub since: i64,
}

impl Going {
    pub fn is_command(&self) -> bool {
        self.name == COMMAND
    }

    /// Whether this finished step is what became of it.
    fn became(&self, kind: &Kind) -> bool {
        match kind {
            Kind::Command { line, .. } | Kind::Look { line, .. } => self.is_command() && self.what == *line,
            Kind::Change { .. } => self.name == PATCH,
            Kind::Tool { name, .. } => self.what.ends_with(name.as_str()),
            _ => false,
        }
    }

    /// The same, when the names do not tell.
    fn may_be(&self, kind: &Kind) -> bool {
        match kind {
            Kind::Command { .. } | Kind::Look { .. } => self.is_command(),
            Kind::Tool { .. } | Kind::Other { .. } => !self.is_command() && self.name != PATCH,
            _ => false,
        }
    }

    /// Codex waits, asks you or goes on with something that has a step of its own.
    fn is_silent(&self) -> bool {
        const NAMES: [&str; 7] = ["wait", "sleep", "exec", "write_stdin", "request_user_input", "send_message_to_user", "update_plan"];
        !self.is_command() && NAMES.iter().any(|name| self.name.starts_with(name))
    }
}

/// What Codex did since one message of yours.
#[derive(Default)]
pub struct Turn {
    /// Every turn has another number.
    pub id: usize,
    /// When it began here.
    pub seen: i64,
    pub message: String,
    pub steps: Vec<Step>,
    pub going: Vec<Going>,
    size: usize,
    pub is_done: bool,
    /// The letters of everything Codex said, one line for each time.
    said: String,
}

/// The message that is looked for.
struct Wanted {
    message: String,
    /// When Codex began to work on it, when the search began and when to look again.
    since: i64,
    began: i64,
    due: i64,
}

#[derive(Default)]
pub struct Session {
    file: Option<PathBuf>,
    at: u64,
    rest: Vec<u8>,
    /// The newest one is the last.
    pub turns: Vec<Turn>,
    /// The first turn is the first one of the chat.
    pub is_whole: bool,
    count: usize,
    search: Option<Receiver<Option<Found>>>,
    wanted: Option<Wanted>,
}

fn wall() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64)
}

/// The letters of a message without its spaces, so it does not matter where a line was broken.
fn letters(text: &str) -> Vec<char> {
    text.chars().filter(|ch| !ch.is_whitespace() && !ch.is_control() && *ch != '\u{200b}').take(ENOUGH * 4).collect()
}

/// Whether the message on the screen is the one in the file.
pub fn is_same(shown: &str, written: &str) -> bool {
    let (shown, written) = (letters(shown), letters(written));
    // A long paste is only named on the screen.
    let paste = shown.windows(7).position(|part| part.iter().collect::<String>() == "[Pasted");
    let count = paste.unwrap_or(shown.len()).min(ENOUGH);
    let is_whole = shown.len() >= ENOUGH || paste.is_some() || shown.len() == written.len();
    (count > 0 || paste.is_some()) && is_whole && written.len() >= count && shown[..count] == written[..count]
}

/// Text as it can stand in a cell: no colors, no control characters and nothing that turns the direction of the text around.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(LONGEST_LINE));
    let mut chars = text.chars().peekable();
    let mut column = 0;
    while let Some(ch) = chars.next() {
        match ch {
            '\x1b' => match chars.next() {
                Some('[') => drop(chars.by_ref().find(|ch| ('\x40'..='\x7e').contains(ch))),
                Some(']' | 'P' | '_' | '^' | 'X') => {
                    while let Some(ch) = chars.next() {
                        if ch == '\x07' || (ch == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\t' => {
                let wide = 4 - column % 4;
                out.extend(std::iter::repeat_n(' ', wide));
                column += wide;
            }
            '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' => {}
            ch if ch.is_control() => {}
            ch => {
                out.push(ch);
                column += 1;
            }
        }
        if column >= LONGEST_LINE {
            out.push('…');
            break;
        }
    }
    out
}

fn lines(text: &str) -> Vec<String> {
    let all: Vec<&str> = text.trim_end().lines().collect();
    // A progress bar writes over itself. Only its last state counts.
    let line = |line: &&str| clean(line.trim_end_matches('\r').rsplit('\r').next().unwrap_or_default());
    if all.len() <= MOST_LINES {
        return all.iter().map(line).collect();
    }
    let half = MOST_LINES / 2;
    let left_out = format!("··· {} lines left out", all.len() - half * 2);
    all[..half].iter().map(line).chain([left_out]).chain(all[all.len() - half..].iter().map(line)).collect()
}

/// `[zsh, -lc, ls]` as you would type it.
fn typed(command: &Value) -> String {
    let words: Vec<&str> = command.as_array().map(|words| words.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    match words[..] {
        [_, "-lc" | "-c", line] => line.into(),
        _ => command.as_str().map_or_else(|| words.join(" "), String::from),
    }
}

fn duration(value: &Value) -> Option<Duration> {
    Some(Duration::new(value["secs"].as_u64()?, value["nanos"].as_u64()?.min(999_999_999) as u32))
}

pub fn numbered(text: &str, is_new: bool) -> Vec<Row> {
    text.lines().take(MOST_LINES).enumerate().map(|(i, line)| Row { old: (!is_new).then_some(i + 1), new: is_new.then_some(i + 1), text: clean(line) }).collect()
}

/// The rows of `@@ -1,3 +1,4 @@` and what follows.
pub fn changed(diff: &str) -> Vec<Row> {
    let (mut old, mut new, mut rows) = (0, 0, Vec::new());
    for line in diff.lines().take(MOST_LINES) {
        let Some(sign) = line.chars().next() else { continue };
        if sign == '@' {
            let number = |sign: char| line.split(sign).nth(1)?.split([',', ' ']).next()?.parse().ok();
            (old, new) = (number('-').unwrap_or(1), number('+').unwrap_or(1));
            if !rows.is_empty() {
                rows.push(Row { old: None, new: None, text: String::new() });
            }
            continue;
        }
        let text = clean(&line[sign.len_utf8()..]);
        match sign {
            '-' => rows.push(Row { old: Some(old), new: None, text }),
            '+' => rows.push(Row { old: None, new: Some(new), text }),
            ' ' => rows.push(Row { old: Some(old), new: Some(new), text }),
            _ => continue,
        }
        old += usize::from(sign != '+');
        new += usize::from(sign != '-');
    }
    rows
}

/// `ContextCompaction` as words.
fn words_of(name: &str) -> String {
    let mut words = String::new();
    for ch in name.chars().take(60) {
        if ch.is_uppercase() && !words.is_empty() {
            words.push(' ');
        }
        words.extend(if words.is_empty() { ch.to_uppercase().collect::<Vec<_>>() } else { ch.to_lowercase().collect() });
    }
    clean(&words.replace(['_', '.'], " "))
}

/// `text: hello  count: 3`
fn named(input: &serde_json::Map<String, Value>) -> String {
    input.iter().map(|(name, value)| format!("{name}: {}", value.as_str().map_or_else(|| value.to_string(), String::from))).collect::<Vec<_>>().join("  ")
}

fn texts(content: &Value) -> String {
    let parts = content.as_array().map(Vec::as_slice).unwrap_or_default();
    parts.iter().filter_map(|part| part["text"].as_str()).collect::<Vec<_>>().join("\n")
}

/// One finished thing in the file can be several steps: every changed file is one of its own.
fn kinds(item: &Value) -> Vec<Kind> {
    let text = |name: &str| item[name].as_str().unwrap_or_default();
    match text("type") {
        // What you run yourself with `!` and a chat that was summed up have rows of their own.
        "CommandExecution" if text("source") == "user_shell" => Vec::new(),
        "" | "UserMessage" | "ContextCompaction" => Vec::new(),
        "CommandExecution" => {
            let (line, output) = (typed(&item["command"]), lines(text("aggregated_output")));
            let code = item["exit_code"].as_i64();
            let parts = item["parsed_cmd"].as_array().map(Vec::as_slice).unwrap_or_default();
            let is_look = !parts.is_empty() && parts.iter().all(|part| matches!(part["type"].as_str(), Some("read" | "list_files" | "search")));
            vec![if is_look && code == Some(0) { Kind::Look { line, output } } else { Kind::Command { line, output, code } }]
        }
        "FileChange" => {
            let files = item["changes"].as_object().into_iter().flatten();
            files
                .map(|(path, change)| {
                    let moved = change["move_path"].as_str().map(|to| format!("{path} → {to}"));
                    let content = change["content"].as_str().unwrap_or_default();
                    let (verb, rows) = match change["type"].as_str() {
                        Some("add") => ("New", numbered(content, true)),
                        Some("delete") => ("Deleted", numbered(content, false)),
                        _ => (if moved.is_some() { "Moved" } else { "Edited" }, changed(change["unified_diff"].as_str().unwrap_or_default())),
                    };
                    Kind::Change { verb, file: clean(&moved.unwrap_or_else(|| path.clone())), rows }
                })
                .collect()
        }
        "McpToolCall" => {
            let result = &item["result"];
            let error = result["error"].as_str().or(item["error"].as_str()).or(item["error"]["message"].as_str());
            let input = item["arguments"].as_object().map(named);
            vec![Kind::Tool {
                name: clean(&format!("{} › {}", text("server"), text("tool"))),
                input: clean(&input.unwrap_or_default().replace('\n', " ")),
                output: lines(&error.map_or_else(|| texts(&result["content"]), String::from)),
                is_bad: error.is_some() || text("status") == "failed" || result["isError"].as_bool() == Some(true),
            }]
        }
        "AgentMessage" => vec![Kind::Words(texts(&item["content"]))],
        "Reasoning" => {
            let parts = item["summary_text"].as_array().map(Vec::as_slice).unwrap_or_default();
            let title = |part: &Value| clean(part.as_str()?.lines().find(|line| !line.trim().is_empty())?.trim().trim_matches('*')).into();
            parts.iter().filter_map(title).map(Kind::Thought).collect()
        }
        name => {
            let about = ["query", "path", "url", "title", "tool", "prompt", "message"].iter().map(|name| text(name)).find(|text| !text.is_empty()).unwrap_or_default();
            let name = match name {
                "Extension" => item["kind"].as_str().unwrap_or(name),
                "ImageView" => "Image",
                name => name,
            };
            vec![Kind::Other { name: words_of(name), about: clean(&about.trim_start_matches("file://").replace('\n', " ")) }]
        }
    }
}

/// The value of `"cmd":"..."` in a small program of Codex, for every command it starts, and what else it does.
fn plans(program: &str) -> Vec<Going> {
    let mut found = Vec::new();
    let mut rest = program;
    while let Some(at) = rest.find("tools.") {
        rest = &rest[at + 6..];
        let name: String = rest.chars().take_while(|ch| ch.is_alphanumeric() || *ch == '_').collect();
        if name.is_empty() {
            continue;
        }
        // The next call, but not one inside of this name.
        let end = rest[name.len()..].find("tools.").map_or(rest.len(), |at| name.len() + at);
        let call = &rest[name.len()..end];
        let what = match name.as_str() {
            COMMAND => {
                let value = call.find("cmd").map(|at| call[at + 3..].trim_start_matches(['"', '\'', ':', ' ', '\n']));
                let start = call.find("cmd").and_then(|at| call[at..].find([':']).map(|colon| at + colon + 1));
                // A string of JSON is read as one. Another one is shown as it is, up to its end.
                let line = start.and_then(|start| {
                    let text = call[start..].trim_start();
                    let mut reader = serde_json::Deserializer::from_str(text).into_iter::<String>();
                    reader.next()?.ok()
                });
                let line = line.or_else(|| value.map(|value| value.split(['`', '\'', '\n', '}']).next().unwrap_or_default().into()));
                line.unwrap_or_default()
            }
            PATCH => {
                let files = call.split("File: ").skip(1).filter_map(|part| part.split(['\\', '\n', '"', '`']).next());
                format!("Writing {}", files.collect::<Vec<_>>().join(", "))
            }
            name => format!("Calling {}", name.trim_start_matches("mcp__").replace("__", " › ").replace('_', " ")),
        };
        let input: String = call.trim_start_matches('(').chars().take(LONGEST_INPUT).collect();
        found.push(Going { call: String::new(), name, input: input.split(");").next().unwrap_or_default().into(), what, since: 0 });
    }
    found
}

/// A session file, where to begin to read it, and whether that is its first message.
type Found = (PathBuf, u64, bool);

/// All session files that Codex wrote to since this moment.
fn recent(folder: &Path, since: SystemTime, depth: usize, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() && depth > 0 {
            recent(&path, since, depth - 1, found);
        } else if kind.is_file() && path.extension().is_some_and(|end| end == "jsonl") && entry.metadata().and_then(|meta| meta.modified()).is_ok_and(|time| time >= since) {
            found.push(path);
        }
    }
}

/// `2026-12-25T22:49:18.236Z` in milliseconds.
fn time_of(text: &str) -> Option<i64> {
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    // Days since 1970, with the year starting in March so the leap day is its last one.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    Some((days * 86400 + number(11, 13)? * 3600 + number(14, 16)? * 60 + number(17, 19)?) * 1000 + number(20, 23).unwrap_or(0))
}

/// Where to begin to read a file, when its last message is this one and new enough: a few turns earlier.
fn last_message(file: &Path, message: &str, since: i64) -> Option<(u64, bool)> {
    let mut source = File::open(file).ok()?;
    let size = source.metadata().ok()?.len();
    let start = size.saturating_sub(TAIL);
    source.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    source.take(TAIL).read_to_end(&mut bytes).ok()?;
    let (mut end, mut found, mut count, mut is_first) = (bytes.len(), None, 0, false);
    while count < MOST_TURNS {
        let from = bytes[..end].iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1);
        let line = &bytes[from..end];
        if has(&line[..line.len().min(400)], b"\"UserMessage\"") {
            if found.is_none() {
                let value: Value = serde_json::from_slice(line).ok()?;
                let is_new = time_of(value["timestamp"].as_str().unwrap_or_default()).is_some_and(|time| time >= since - EARLY_MS);
                if !is_new || !is_same(message, &texts(&value["payload"]["item"]["content"])) {
                    return None;
                }
            }
            (found, count) = (Some(start + from as u64), count + 1);
        }
        match from.checked_sub(1) {
            Some(before) => end = before,
            None => {
                is_first = start == 0;
                break;
            }
        }
    }
    found.map(|at| (at, is_first))
}

fn has(line: &[u8], what: &[u8]) -> bool {
    line.windows(what.len()).any(|part| part == what)
}

fn folder() -> Option<PathBuf> {
    // A test never looks into your chats.
    if cfg!(test) {
        return None;
    }
    let codex = std::env::var_os("CODEX_HOME").map(PathBuf::from).or_else(|| Some(home()?.join(".codex")))?;
    Some(codex.join("sessions"))
}

/// Two tabs can have the same message at the same moment. Then nobody knows which one this is. The other one can be written a little
/// earlier, so it has to be the only one twice.
fn find_surely(folder: &Path, message: &str, since: i64) -> Option<Found> {
    let first = find(folder, message, since)?;
    std::thread::sleep(Duration::from_millis(SURE_MS));
    find(folder, message, since).filter(|second| *second == first)
}

fn find(folder: &Path, message: &str, since: i64) -> Option<Found> {
    let mut files = Vec::new();
    recent(folder, UNIX_EPOCH + Duration::from_millis((since - EARLY_MS).max(0) as u64), 3, &mut files);
    let mut found: Vec<_> = files.into_iter().filter_map(|file| last_message(&file, message, since).map(|(at, is_first)| (file, at, is_first))).collect();
    if found.len() == 1 { found.pop() } else { None }
}

fn plain(text: &str) -> String {
    text.chars().filter(|ch| ch.is_alphanumeric()).collect()
}

impl Step {
    /// Something Codex did, and not something it said.
    pub fn is_work(&self) -> bool {
        !matches!(self.kind, Kind::Words(_) | Kind::Thought(_))
    }
}

impl Turn {
    /// Whether this can be the turn that Codex has worked on since this moment. The same words can begin another one, also in another chat.
    pub fn is_since(&self, since: i64) -> bool {
        !self.is_done || self.seen + EARLY_MS >= since
    }

    /// Whether one of our steps stands for this short row of Codex: `• Ran ls`, `• Edited 2 files`, `▸ 6 tool calls · Called echo.say`. A row
    /// that no step stands for has to stay.
    pub fn has(&self, row: &str) -> bool {
        let row = row.trim_start_matches(|ch: char| !ch.is_alphanumeric());
        if row.starts_with(|ch: char| ch.is_ascii_digit()) {
            // The newest one of several has its name there.
            return row.split_once(" · ").is_some_and(|(_, newest)| self.has(newest));
        }
        let any = |test: &dyn Fn(&Kind) -> bool| self.steps.iter().any(|step| test(&step.kind));
        let named = |word: &str| any(&|kind| matches!(kind, Kind::Tool { name, .. } | Kind::Other { name, .. } if name.to_lowercase().contains(word)));
        match row.split_whitespace().next().unwrap_or_default() {
            "Searched" | "Searching" if row.contains(" web") => named("web"),
            "Ran" | "Running" | "Exited" | "Failed" | "Explored" | "Exploring" | "Read" | "Reading" | "Listed" | "Listing" | "Searched" | "Searching" => {
                any(&|kind| matches!(kind, Kind::Command { .. } | Kind::Look { .. })) || self.going.iter().any(Going::is_command)
            }
            "Edited" | "Added" | "Deleted" | "Editing" | "Adding" | "Deleting" => {
                any(&|kind| matches!(kind, Kind::Change { .. })) || self.going.iter().any(|going| going.name == PATCH)
            }
            "Called" | "Calling" => {
                // `echo.say({"text":"hi"})`
                let call = row.split_whitespace().nth(1).unwrap_or_default();
                let tool = plain(call.split('(').next().unwrap_or_default().rsplit('.').next().unwrap_or_default()).to_lowercase();
                let is_it = |name: &str| !tool.is_empty() && plain(name).to_lowercase().ends_with(&tool);
                any(&|kind| matches!(kind, Kind::Tool { name, .. } if is_it(name))) || self.going.iter().any(|going| is_it(&going.what))
            }
            "Viewed" | "Viewing" | "Generated" | "Generating" => named("image"),
            "Updated" => any(&|kind| matches!(kind, Kind::Plan(_))),
            _ => false,
        }
    }

    /// Whether Codex said the words of this row in this turn.
    pub fn says(&self, row: &str) -> bool {
        let row = plain(row);
        !row.is_empty() && (row.len() > 7 && self.said.contains(&row) || self.said.split('\n').any(|said| said == row))
    }

    pub fn count(&self) -> usize {
        self.steps.iter().filter(|step| step.is_work()).count()
    }
}

impl Session {
    /// Another chat may be on the screen.
    pub fn forget(&mut self) {
        let count = self.count;
        *self = Session { count, ..Session::default() };
    }

    /// Follows the turn that began with this message. `since` is when Codex began to work, or nothing when it rests.
    pub fn follow(&mut self, message: Option<&str>, since: Option<i64>, now: i64) {
        self.read(now);
        let (Some(message), Some(since)) = (message, since) else { return };
        if self.file.is_some() && self.turns.last().is_some_and(|turn| is_same(message, &turn.message) && turn.is_since(since)) {
            self.wanted = None;
            return;
        }
        if self.wanted.as_ref().is_none_or(|wanted| wanted.message != message || wanted.since != since) {
            (self.wanted, self.search) = (Some(Wanted { message: message.into(), since, began: now, due: now }), None);
        }
        if let Some(search) = &self.search {
            match search.try_recv() {
                Ok(Some((file, at, is_first))) => {
                    self.forget();
                    (self.file, self.at, self.is_whole) = (Some(file), at, is_first);
                    self.read(now);
                }
                Ok(None) | Err(TryRecvError::Disconnected) => self.search = None,
                Err(TryRecvError::Empty) => {}
            }
        } else if let Some(wanted) = &mut self.wanted
            && now >= wanted.due
            && now - wanted.began < GIVE_UP_MS
            && let Some(folder) = folder()
        {
            wanted.due = now + AGAIN_MS;
            let since = wall() - (now - since);
            let (send, receive) = channel();
            let message = message.to_string();
            std::thread::spawn(move || send.send(find_surely(&folder, &message, since)));
            self.search = Some(receive);
        }
    }

    #[cfg(test)]
    pub fn example(seed: usize) -> Session {
        let file = std::env::temp_dir().join(format!("moonstone-example-{}", std::process::id()));
        fs::write(&file, "x").unwrap();
        let mut session = Session { file: Some(file), at: 1, turns: vec![Turn { id: 1, seen: i64::MAX / 2, message: "hello".into(), ..Turn::default() }], ..Session::default() };
        let text = "one हिन्दी\n\ttwo 你好 👩\u{200d}💻 \x1b[31mred\x1b[0m\r\nthree\u{202e} x\u{301}".repeat(1 + seed % 9);
        let change = |i: usize| (0..i % 40).map(|k| Row { old: (k % 3 != 1).then_some(k + 1), new: (k % 3 != 2).then_some(k + 1), text: clean(&text[..]) }).collect();
        for i in 0..seed % 23 {
            let kind = match (seed + i) % 9 {
                0 => Kind::Command { line: format!("cat <<E\n{text}\nE"), output: lines(&text), code: [Some(0), Some(3), None][i % 3] },
                1 => Kind::Look { line: text.clone(), output: lines(&text) },
                2 => Kind::Change { verb: "Edited", file: format!("/work/{i}/नया.rs"), rows: change(seed + i) },
                3 => Kind::Tool { name: "a › b".into(), input: clean(&text), output: lines(&text), is_bad: i % 2 == 0 },
                4 => Kind::Thought(clean(&text)),
                5 => Kind::Words(format!("onetwo and more {text}")),
                6 => Kind::Plan(vec![(clean(&text), true, false), ("next".into(), false, true)]),
                7 => Kind::Other { name: "Web search".into(), about: clean(&text) },
                _ => Kind::Command { line: String::new(), output: Vec::new(), code: Some(0) },
            };
            session.add(kind, None, 0);
        }
        if seed % 3 == 0 {
            session.turns[0].going.push(Going { call: "c".into(), name: [COMMAND, "x"][seed % 2].into(), input: String::new(), what: text, since: 0 });
        }
        session
    }

    pub fn is_known(&self) -> bool {
        self.file.is_some() && !self.turns.is_empty()
    }

    /// The turns that began with these messages, the newest message first.
    pub fn turns_of(&self, messages: &[String]) -> Vec<Option<usize>> {
        let mut end = self.turns.len();
        let mut find = |message: &String| -> Option<usize> {
            let at = self.turns[..end].iter().rposition(|turn| is_same(message, &turn.message))?;
            end = at;
            Some(at)
        };
        messages.iter().map(&mut find).collect()
    }

    pub fn is_searching(&self) -> bool {
        self.search.is_some()
    }

    /// Takes in what was written since the last time.
    fn read(&mut self, now: i64) -> bool {
        let Some(file) = &self.file else { return false };
        let size = fs::metadata(file).map_or(0, |meta| meta.len());
        if size == self.at {
            return false;
        }
        let mut bytes = std::mem::take(&mut self.rest);
        let read = File::open(file).and_then(|mut source| {
            source.seek(SeekFrom::Start(self.at))?;
            source.take(MOST_READ as u64).read_to_end(&mut bytes)
        });
        let Ok(count) = read.ok().filter(|_| size > self.at).ok_or(()) else {
            // It was replaced or is gone.
            self.forget();
            return true;
        };
        self.at += count as u64;
        let end = bytes.iter().rposition(|byte| *byte == b'\n').map_or(0, |at| at + 1);
        for line in bytes[..end].split(|byte| *byte == b'\n') {
            // Most lines are not about steps, and some of those are very long.
            let start = &line[..line.len().min(400)];
            if [&b"item_completed"[..], b"_call", b"task_complete", b"turn_aborted"].iter().any(|what| has(start, what))
                && let Ok(value) = serde_json::from_slice::<Value>(line)
            {
                self.take(&value["payload"], now);
            }
        }
        // A line without an end would grow for ever.
        self.rest = if bytes.len() - end > MOST_READ { Vec::new() } else { bytes[end..].to_vec() };
        true
    }

    fn take(&mut self, entry: &Value, now: i64) {
        let is_message = entry["item"]["type"] == "UserMessage";
        if is_message {
            // What runs goes on when you say something in between.
            let going = self.turns.last_mut().filter(|turn| !turn.is_done).map(|turn| std::mem::take(&mut turn.going));
            self.turns.push(Turn { seen: now, going: going.unwrap_or_default(), ..Turn::default() });
        }
        // Whatever comes before the first message belongs to nobody.
        let Some(last) = self.turns.len().checked_sub(1) else { return };
        let turn = &mut self.turns[last];
        let text = |name: &str| entry[name].as_str().unwrap_or_default();
        let call = text("call_id");
        match text("type") {
            "item_completed" => {
                let item = &entry["item"];
                if is_message {
                    self.count += 1;
                    (turn.id, turn.message) = (self.count, texts(&item["content"]));
                    let mut size: usize = self.turns.iter().map(|turn| turn.size).sum();
                    while self.turns.len() > MOST_TURNS || size > MOST_LETTERS && self.turns.len() > 1 {
                        size -= self.turns.remove(0).size;
                        self.is_whole = false;
                    }
                    return;
                }
                let took = duration(&item["duration"]);
                for kind in kinds(item) {
                    let turn = &mut self.turns[last];
                    let same = turn.going.iter().position(|going| going.became(&kind));
                    if let Some(at) = same.or_else(|| turn.going.iter().position(|going| going.may_be(&kind))) {
                        turn.going.remove(at);
                    }
                    self.add(kind, took, now);
                }
            }
            "custom_tool_call" => {
                turn.going.extend(plans(text("input")).into_iter().filter(|going| !going.is_silent()).map(|going| Going { call: call.into(), since: now, ..going }));
            }
            "function_call" => {
                let input: Value = serde_json::from_str(text("arguments")).unwrap_or_default();
                if let ("update_plan", Some(steps)) = (text("name"), input["plan"].as_array()) {
                    let step = |step: &Value| Some((clean(step["step"].as_str()?), step["status"] == "completed", step["status"] == "in_progress"));
                    turn.steps.retain(|step| !matches!(step.kind, Kind::Plan(_)));
                    return self.add(Kind::Plan(steps.iter().filter_map(step).collect()), None, now);
                }
                let input = input.as_object().map_or(String::new(), named);
                let what = format!("Calling {}", clean(text("name")).replace('_', " "));
                let going = Going { call: call.into(), name: text("name").into(), input, what, since: now };
                if !going.is_silent() {
                    turn.going.push(going);
                }
            }
            name if name.ends_with("_call_output") => {
                let output = entry["output"].as_str().map_or_else(|| texts(&entry["output"]), String::from);
                let is_bad = output.starts_with("Script failed") || output.starts_with("unsupported call");
                // A command can go on after its call. Its step comes when it ends.
                let is_over = |going: &Going| going.call == call && (is_bad || !going.is_command());
                let (over, going): (Vec<Going>, Vec<Going>) = std::mem::take(&mut turn.going).into_iter().partition(is_over);
                turn.going = going;
                // Not every tool leaves a step in the file. What is known about it then comes from the call itself.
                for going in over.into_iter().filter(|going| !going.is_command() && going.name != PATCH) {
                    let output = lines(output.split_once("Output:\n").map_or(output.as_str(), |(_, rest)| rest));
                    let name = clean(going.what.trim_start_matches("Calling "));
                    self.add(Kind::Tool { name, input: clean(&going.input.replace('\n', " ")), output, is_bad }, None, now);
                }
            }
            "task_complete" | "turn_aborted" => {
                turn.going.clear();
                turn.is_done = true;
            }
            _ => {}
        }
    }

    fn add(&mut self, kind: Kind, took: Option<Duration>, now: i64) {
        self.count += 1;
        let Some(turn) = self.turns.last_mut() else { return };
        turn.size += match &kind {
            Kind::Command { output, .. } | Kind::Look { output, .. } | Kind::Tool { output, .. } => output.iter().map(|line| line.len() + 24).sum(),
            Kind::Change { rows, .. } => rows.iter().map(|row| row.text.len() + 56).sum(),
            _ => 200,
        };
        if let Kind::Words(text) = &kind {
            turn.said += &(plain(text) + "\n");
        }
        turn.steps.push(Step { id: self.count, kind, took, seen: now });
        // In an endless turn the oldest steps lose what they printed.
        for step in &mut turn.steps {
            if turn.size <= MOST_LETTERS {
                break;
            }
            if let Kind::Command { output, .. } | Kind::Look { output, .. } | Kind::Tool { output, .. } = &mut step.kind
                && output.len() > 1
            {
                turn.size -= output.iter().map(|line| line.len() + 24).sum::<usize>().min(turn.size);
                *output = vec!["··· too long ago to keep".into()];
            }
        }
        if turn.steps.len() > MOST_STEPS {
            turn.steps.drain(..MOST_STEPS / 10);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn line(text: &str) -> String {
        format!("{{\"timestamp\":\"2026-12-25T22:49:18.236Z\",\"type\":\"event_msg\",\"payload\":{text}}}\n")
    }

    fn message(text: &str) -> String {
        line(&format!(r#"{{"type":"item_completed","item":{{"type":"UserMessage","content":[{{"type":"text","text":"{text}"}}]}}}}"#))
    }

    fn session(name: &str, text: &str) -> (Session, PathBuf) {
        let file = std::env::temp_dir().join(format!("moonstone-session-{}-{name}.jsonl", std::process::id()));
        fs::write(&file, text).unwrap();
        (Session { file: Some(file.clone()), ..Session::default() }, file)
    }

    #[test]
    fn reads_every_kind_of_step() {
        let command = r#"{"type":"item_completed","item":{"type":"CommandExecution","command":["/bin/zsh","-lc","npm test"],"parsed_cmd":[{"type":"unknown"}],"status":"failed","aggregated_output":"\u001b[31mred\u001b[0m\tx\n10%\r100%\n","exit_code":3,"duration":{"secs":1,"nanos":5}}}"#;
        let look = r#"{"type":"item_completed","item":{"type":"CommandExecution","command":["/bin/zsh","-lc","cat a.rs"],"parsed_cmd":[{"type":"read"}],"aggregated_output":"fn\n","exit_code":0}}"#;
        let change = r#"{"type":"item_completed","item":{"type":"FileChange","changes":{"/w/a.css":{"type":"update","unified_diff":"@@ -3,2 +3,2 @@\n a\n-b\n+c\n@@ -20 +20 @@\n-x\n+y\n","move_path":null},"/w/b.ts":{"type":"add","content":"one\ntwo\n"}}}}"#;
        let tool = r#"{"type":"item_completed","item":{"type":"McpToolCall","server":"echo","tool":"say","arguments":{"text":"hi"},"status":"completed","result":{"content":[{"type":"text","text":"echo"}]}}}"#;
        let others = [
            r#"{"type":"item_completed","item":{"type":"Reasoning","summary_text":["**Checking the button**\n\nI look."]}}"#,
            r#"{"type":"item_completed","item":{"type":"ContextCompaction","id":"x"}}"#,
            r#"{"type":"item_completed","item":{"type":"CommandExecution","source":"user_shell","command":["sh","-c","ls"],"exit_code":0}}"#,
            r#"{"type":"item_completed","item":{"type":"ImageView","path":"file:///w/a.png"}}"#,
            r#"{"type":"item_completed","item":{"type":"Extension","kind":"web.search","query":"rust"}}"#,
        ];
        let text = [message("go on"), line(command), line(look), line(change), line(tool)].concat() + &others.map(line).concat();
        let (mut session, file) = session("kinds", &text);
        assert!(session.read(5) && !session.read(6));
        let kinds: Vec<&Kind> = session.turns[0].steps.iter().map(|step| &step.kind).collect();
        assert_eq!(kinds[0], &Kind::Command { line: "npm test".into(), output: vec!["red x".into(), "100%".into()], code: Some(3) });
        assert_eq!(kinds[1], &Kind::Look { line: "cat a.rs".into(), output: vec!["fn".into()] });
        let Kind::Change { verb: "Edited", rows, .. } = kinds[2] else { panic!("{:?}", kinds[2]) };
        assert_eq!(
            rows.iter().map(|row| (row.old, row.new)).collect::<Vec<_>>(),
            [(Some(3), Some(3)), (Some(4), None), (None, Some(4)), (None, None), (Some(20), None), (None, Some(20))]
        );
        assert!(matches!(kinds[3], Kind::Change { verb: "New", rows, .. } if rows.len() == 2));
        assert!(matches!(kinds[4], Kind::Tool { name, input, is_bad: false, .. } if name == "echo › say" && input == "text: hi"));
        assert_eq!(
            kinds[5..],
            [
                &Kind::Thought("Checking the button".into()),
                &Kind::Other { name: "Image".into(), about: "/w/a.png".into() },
                &Kind::Other { name: "Web search".into(), about: "rust".into() }
            ]
        );
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn survives_what_it_does_not_know() {
        let strange = [
            "not json\n",
            "{\"payload\":{\"type\":\"item_completed\"}}\n",
            "{\"payload\":{\"type\":\"item_completed\",\"item\":7}}\n",
            "\u{0}\u{0}\n",
            "{\"payload\":{\"type\":\"custom_tool_call\",\"input\":\"tools.exec_command({cmd:`a ${b}`}); tools.\"}}\n",
            "{\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"CommandExecution\",\"command\":{\"a\":1},\"duration\":\"long\",\"exit_code\":\"x\"}}}\n",
            "{\"payload\":{\"type\":\"custom_tool_call\",\"input\":\"python -m tools.devtools.run; tools.tools.tools.x\"}}\n",
            "{\"payload\":{\"type\":\"item_completed\",\"item\":{\"type\":\"FileChange\",\"changes\":{\"a\":{\"type\":\"update\",\"unified_diff\":\"@@\\n+é\\n\"}}}}}\n",
        ];
        let (mut session, file) = session("strange", &(message("x") + &strange.concat() + "{\"half"));
        session.read(1);
        assert_eq!(session.turns[0].steps.len(), 2);
        assert_eq!(session.rest, b"{\"half");
        // The other half comes later, and then the file is gone.
        File::options().append(true).open(&file).unwrap().write_all(b"\": 1}\n").unwrap();
        assert!(session.read(2) && session.rest.is_empty());
        fs::remove_file(&file).unwrap();
        assert!(session.read(3) && !session.is_known());
    }

    #[test]
    fn knows_what_runs_right_now() {
        let call = r#"{"type":"custom_tool_call","call_id":"c1","input":"const [a,b]=await Promise.all([tools.exec_command({\"cmd\":\"echo \\\"a\\\"\"}),tools.exec_command({cmd:\"ls\"}),tools.mcp__echo__say({})])"}"#;
        let (mut session, file) = session("going", &(message("x") + &line(call)));
        session.read(1);
        let going = |session: &Session| session.turns[0].going.iter().map(|going| going.what.clone()).collect::<Vec<_>>();
        assert_eq!(going(&session), ["echo \"a\"", "ls", "Calling echo › say"]);
        let mut more = File::options().append(true).open(&file).unwrap();
        more.write_all(line(r#"{"type":"item_completed","item":{"type":"CommandExecution","command":["sh","-c","ls"],"exit_code":0}}"#).as_bytes()).unwrap();
        session.read(2);
        assert_eq!(going(&session), ["echo \"a\"", "Calling echo › say"]);
        // The call is over. The command goes on, and the tool has left no step of its own.
        more.write_all(line(r#"{"type":"custom_tool_call_output","call_id":"c1","output":[{"text":"Script completed\nOutput:\n"},{"text":"done"}]}"#).as_bytes()).unwrap();
        session.read(3);
        assert_eq!(going(&session), ["echo \"a\""]);
        assert!(matches!(&session.turns[0].steps[1].kind, Kind::Tool { name, output, is_bad: false, .. } if name == "echo › say" && output.last().unwrap() == "done"));
        let calls = [
            r#"{"type":"item_completed","item":{"type":"CommandExecution","command":["sh","-c","something else"],"exit_code":0}}"#,
            r#"{"type":"custom_tool_call","call_id":"c2","input":"const r = await tools.view_image({path:\"/w/a.png\"}); image(r);"}"#,
            r#"{"type":"custom_tool_call_output","call_id":"c2","output":"Script failed\nOutput:\nno such file"}"#,
            r#"{"type":"function_call","call_id":"c3","name":"wait","arguments":"{}"}"#,
            r#"{"type":"function_call_output","call_id":"c3","output":""}"#,
            r#"{"type":"function_call","call_id":"c5","name":"request_user_input","arguments":"{}"}"#,
            r#"{"type":"function_call","call_id":"c4","name":"browser_tabs","arguments":"{\"action\":\"list\"}"}"#,
            r#"{"type":"function_call_output","call_id":"c4","output":"two"}"#,
        ];
        more.write_all(calls.map(line).concat().as_bytes()).unwrap();
        session.read(4);
        assert!(going(&session).is_empty());
        let tool = |step: &Step| if let Kind::Tool { name, input, is_bad, .. } = &step.kind { Some((name.clone(), input.clone(), *is_bad)) } else { None };
        let tools: Vec<(String, String, bool)> = session.turns[0].steps.iter().filter_map(tool).collect();
        assert_eq!(tools[1..], [("view image".into(), "{path:\"/w/a.png\"}".into(), true), ("browser tabs".into(), "action: list".into(), false)]);
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn a_row_only_goes_when_a_step_stands_for_it() {
        let command = r#"{"type":"item_completed","item":{"type":"CommandExecution","command":["sh","-c","ls"],"exit_code":0}}"#;
        let tool = r#"{"type":"item_completed","item":{"type":"McpToolCall","server":"echo","tool":"say","result":{"content":[]}}}"#;
        let (mut session, file) = session("has", &(message("x") + &line(command) + &line(tool)));
        session.read(1);
        let has = |row: &str| session.turns[0].has(row);
        for row in
            ["• Ran ls", "◦ Running ls", "• Explored", "    ⌕ Explored files · ran 1 command", "    ▸ 6 tool calls · Called echo.say", "• Called echo.say({\"text\":\"hi\"})"]
        {
            assert!(has(row), "{row}");
        }
        for row in [
            "• Edited a.rs (+1 -1)",
            "• Viewed image dot.png",
            "• Called other.tool()",
            "• Searched the web for rust",
            "• Something new",
            "▸ 2 tool calls · Generated image",
            "• Updated Plan",
            "▸ 3 tool calls",
        ] {
            assert!(!has(row), "{row}");
        }
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn the_same_words_can_begin_another_turn() {
        let done = line(r#"{"type":"task_complete"}"#);
        let (mut session, file) = session("again", &(message("go on") + &done));
        session.read(1_000);
        // Codex still works on it, or began a moment ago. Later it is another turn, perhaps in another chat.
        assert!(session.turns[0].is_since(900) && session.turns[0].is_since(3_000) && !session.turns[0].is_since(60_000));
        session.follow(Some("go on"), Some(60_000), 60_100);
        assert!(session.wanted.is_some());
        File::options().append(true).open(&file).unwrap().write_all(message("go on").as_bytes()).unwrap();
        session.follow(Some("go on"), Some(60_000), 60_200);
        assert!(session.wanted.is_none() && session.turns.len() == 2 && session.turns[1].is_since(90_000));
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn finds_the_file_of_this_tab() {
        assert!(is_same("fix the padding", "fix the\npadding") && !is_same("fix", "fix the padding") && !is_same("", "x"));
        let long = "a long message that goes on and on and on for more than forty letters";
        assert!(is_same("मैं यह ठीक करूँ", "मैं यह\nठीक करूँ") && !is_same("मैं यह ठीक करूँ", "मैं कुछ और"));
        assert!(is_same(long, &format!("{long} and even longer")) && is_same("see [Pasted Content 1200 chars]", "see all of this text"));
        assert_eq!(time_of("2026-12-25T22:49:18.236Z"), Some(1_798_238_958_236));
        let folder = std::env::temp_dir().join(format!("moonstone-find-{}", std::process::id()));
        fs::create_dir_all(folder.join("2026/12/25")).unwrap();
        let since = 1_798_238_958_000;
        let write = |name: &str, text: &str| fs::write(folder.join("2026/12/25").join(name), text).unwrap();
        write("rollout-a.jsonl", &(message("hello") + &message("fix it")));
        write("rollout-b.jsonl", &message("something else"));
        let (file, at, is_first) = find(&folder, "fix it", since).unwrap();
        assert!(file.ends_with("rollout-a.jsonl") && at == 0 && is_first);
        let mut session = Session { file: Some(file), at, ..Session::default() };
        session.read(1);
        let messages = |names: &[&str]| session.turns_of(&names.iter().map(|name| name.to_string()).collect::<Vec<_>>());
        assert_eq!(
            (messages(&["fix it", "hello"]), messages(&["hello", "fix it"]), messages(&["fix it", "fix it"])),
            (vec![Some(1), Some(0)], vec![Some(0), None], vec![Some(1), None])
        );
        // An old one does not count, and neither do two of them.
        assert!(find(&folder, "fix it", since + 60_000).is_none());
        write("rollout-c.jsonl", &message("fix it"));
        assert!(find(&folder, "fix it", since).is_none());
        fs::remove_dir_all(folder).unwrap();
    }
}
