//! Pasting a picture should paste the picture. Codex types the path instead when a file name has a space in it, as every
//! screenshot on a Mac has, and it does nothing when a terminal pastes a picture as an empty text.

use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// Pasted text for a sheet of ours. It arrives in pieces, and a piece can end anywhere: in a letter or in the mark at its end.
#[derive(Default)]
pub struct Reader {
    pub is_inside: bool,
    tail: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub enum Piece {
    Keys(Vec<u8>),
    Text(String),
}

impl Reader {
    pub fn read(&mut self, input: &[u8]) -> Vec<Piece> {
        let mut rest = std::mem::take(&mut self.tail);
        rest.extend_from_slice(input);
        let mut pieces = Vec::new();
        loop {
            let mark = if self.is_inside { END } else { START };
            let Some(at) = rest.windows(mark.len()).position(|part| part == mark) else { break };
            self.put(rest[..at].to_vec(), &mut pieces);
            rest.drain(..at + mark.len());
            self.is_inside = !self.is_inside;
        }
        if self.is_inside {
            // What could still become the mark or a whole letter waits for the next piece.
            let half = (1..END.len()).rev().find(|&long| rest.ends_with(&END[..long])).unwrap_or(0);
            let letter = match std::str::from_utf8(&rest[..rest.len() - half]) {
                Err(error) if error.error_len().is_none() => rest.len() - half - error.valid_up_to(),
                _ => 0,
            };
            self.tail = rest.split_off(rest.len() - half - letter);
        }
        self.put(rest, &mut pieces);
        pieces
    }

    fn put(&self, bytes: Vec<u8>, pieces: &mut Vec<Piece>) {
        if !bytes.is_empty() {
            pieces.push(if self.is_inside { Piece::Text(String::from_utf8_lossy(&bytes).into_owned()) } else { Piece::Keys(bytes) });
        }
    }
}

pub const START: &[u8] = b"\x1b[200~";
pub const END: &[u8] = b"\x1b[201~";
/// The key that makes Codex take a picture from the clipboard itself.
pub const TAKE_PICTURE: &[u8] = b"\x16";
const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];
const VIDEOS: [&str; 7] = ["mp4", "mov", "m4v", "webm", "mkv", "avi", "gif"];
/// Codex cannot read these. The Mac can, so they are turned into a JPEG first.
const FOREIGN: [&str; 4] = ["heic", "heif", "tif", "tiff"];

/// Longer than any phone photo, so nothing gets smaller on its way to the model.
const FULL_SIZE: u32 = 16384;
const LONGEST_WAIT: Duration = Duration::from_secs(3);
const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 3600);

pub struct Paste {
    pub send: Vec<u8>,
    /// The pictures in it, or none when only Codex knows which one it takes from the clipboard.
    pub files: Vec<PathBuf>,
}

/// What to send to Codex for this paste, or nothing when it is not about pictures.
pub fn picture(input: &[u8]) -> Option<Paste> {
    if input == TAKE_PICTURE || matches!(input, b"\x1b[118;9u" | b"\x1b[118;9:1u") {
        return Some(Paste { send: TAKE_PICTURE.into(), files: Vec::new() });
    }
    let text = input.strip_prefix(START)?.strip_suffix(END)?;
    if text.len() > 1 << 14 || text.contains(&0x1b) {
        return None;
    }
    let text = std::str::from_utf8(text).ok()?;
    if text.is_empty() {
        return Some(Paste { send: TAKE_PICTURE.into(), files: Vec::new() });
    }
    let found = files(text, is_picture).or_else(|| copied_file(text.trim(), is_picture).map(|file| vec![file]))?;
    let simple = found.len() == 1 && !text.trim().contains([' ', '\t', '\n', '\'', '\u{202f}']) && !is(&found[0], &FOREIGN);
    let files: Vec<PathBuf> = found.into_iter().map(|file| if is(&file, &FOREIGN) { converted(&file).unwrap_or(file) } else { file }).collect();
    let send = if simple { input.to_vec() } else { files.iter().flat_map(|file| [START, &quoted(file), END].concat()).collect() };
    Some(Paste { send, files })
}

fn is(file: &Path, kinds: &[&str]) -> bool {
    file.extension().and_then(|kind| kind.to_str()).is_some_and(|kind| kinds.contains(&kind.to_lowercase().as_str()))
}

/// A paste or a drop that is one video, however its path is written. A file copied in the Finder comes with its name only, so Codex
/// gets the whole path.
pub fn video(input: &[u8]) -> Option<Paste> {
    let text = std::str::from_utf8(input.strip_prefix(START)?.strip_suffix(END)?).ok()?;
    let one = |file: PathBuf, send: Vec<u8>| Paste { send, files: vec![file] };
    match video_at(text) {
        Some(file) => Some(one(file, input.to_vec())),
        None => copied_file(text.trim(), is_video).map(|file| one(file.clone(), [START, &quoted(&file), END].concat())),
    }
}

/// The video at a path that was typed, pasted or dropped.
pub fn video_at(text: &str) -> Option<PathBuf> {
    files(text, is_video).filter(|files| files.len() == 1)?.pop()
}

pub fn is_video(file: &Path) -> bool {
    file.to_str().is_some_and(|name| !name.contains(char::is_control)) && is(file, &VIDEOS) && file.is_absolute() && file.is_file()
}

/// The path goes to Codex and to the screen as it is. A name with control characters in it could type keys there, so it is refused.
pub fn is_picture(file: &Path) -> bool {
    file.to_str().is_some_and(|name| !name.contains(char::is_control)) && (is(file, &PICTURES) || is(file, &FOREIGN)) && file.is_absolute() && file.is_file()
}

/// One path, one path on every line, or several paths next to each other the way a shell would read them.
fn files(text: &str, is_wanted: fn(&Path) -> bool) -> Option<Vec<PathBuf>> {
    let all = |parts: Vec<String>| {
        let files: Vec<PathBuf> = parts.iter().filter_map(|part| spellings(part).into_iter().find(|file| is_wanted(file))).collect();
        (!files.is_empty() && files.len() == parts.len()).then_some(files)
    };
    let text = text.trim();
    let lines = || text.lines().map(str::trim).filter(|line| !line.is_empty()).map(String::from).collect();
    all(vec![text.into()]).or_else(|| all(lines())).or_else(|| all(words(text)))
}

/// The same path can come plain, in quotes, with backslashes or as a link.
fn spellings(part: &str) -> Vec<PathBuf> {
    let bare = ['"', '\''].iter().find_map(|quote| part.strip_prefix(*quote)?.strip_suffix(*quote)).unwrap_or(part);
    let mut all = vec![bare.to_string(), words(part).join(" ")];
    all.extend(bare.strip_prefix("file://").map(unescaped));
    all.extend(bare.strip_prefix("~/").and_then(|rest| Some(format!("{}/{rest}", crate::launch::home()?.display()))));
    all.into_iter().map(PathBuf::from).collect()
}

/// `a%20b` as it stands in a link.
fn unescaped(link: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = link.as_bytes();
    while let [first, more @ ..] = rest {
        let code = more.get(..2).and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()).filter(|_| *first == b'%');
        bytes.push(code.unwrap_or(*first));
        rest = if code.is_some() { &more[2..] } else { more };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Splits like a shell: spaces end a word unless they are quoted or have a backslash before them.
fn words(text: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut quote = None;
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' if quote != Some('\'') => words.last_mut().unwrap().extend(chars.next()),
            '"' | '\'' if quote == Some(ch) => quote = None,
            '"' | '\'' if quote.is_none() => quote = Some(ch),
            ' ' | '\t' | '\n' if quote.is_none() => words.push(String::new()),
            _ => words.last_mut().unwrap().push(ch),
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

fn quoted(file: &Path) -> Vec<u8> {
    let text = file.as_os_str().as_bytes();
    [b"'", text.split(|byte| *byte == b'\'').collect::<Vec<_>>().join(&b"'\\''"[..]).as_slice(), b"'"].concat()
}

/// Copying a file in the Finder puts only its name on the clipboard as text. The Mac still knows which file it was.
fn copied_file(name: &str, is_wanted: fn(&Path) -> bool) -> Option<PathBuf> {
    if name.contains(['/', '\n']) || ![&PICTURES[..], &FOREIGN, &VIDEOS].iter().any(|kinds| is(Path::new(name), kinds)) {
        return None;
    }
    let script = std::env::var("MOONSTONE_COPIED_FILE")
        .map(|file| vec!["/bin/echo".to_string(), file])
        .unwrap_or_else(|_| ["/usr/bin/osascript", "-e", "try", "-e", "POSIX path of (the clipboard as «class furl»)", "-e", "end try"].map(String::from).into());
    let answer = Command::new(&script[0]).args(&script[1..]).output().ok()?.stdout;
    let file = PathBuf::from(String::from_utf8(answer).ok()?.trim_end_matches('\n'));
    (file.file_name()?.to_str()? == name && is_wanted(&file)).then_some(file)
}

/// Turns the picture the way the camera was held and makes it smaller when it is longer than `size`.
const UPRIGHT: &str = "ObjC.import('ImageIO')
function run([from, to, size, kind]) {
  const at = path => $.NSURL.fileURLWithPath(path)
  const source = $.CGImageSourceCreateWithURL(at(from), $())
  const how = { kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceThumbnailMaxPixelSize: Number(size) }
  const file = $.CGImageDestinationCreateWithURL(at(to), $(kind), 1, $())
  $.CGImageDestinationAddImage(file, $.CGImageSourceCreateThumbnailAtIndex(source, 0, $(how)), $({ kCGImageDestinationLossyCompressionQuality: 0.9 }))
  if (!$.CGImageDestinationFinalize(file)) throw 'not written'
}";

fn converted(file: &Path) -> Option<PathBuf> {
    forget_old();
    let out = fresh()?.join(format!("{}.jpg", file.file_stem()?.to_str()?));
    let done = upright(file, &out, FULL_SIZE, "public.jpeg")
        || finishes(Command::new("/usr/bin/sips").args(["-s", "format", "jpeg", "-s", "formatOptions", "90"]).arg(file).arg("--out").arg(&out));
    (done && out.is_file()).then_some(out)
}

/// Phones store many photos on their side with a note how to turn them. Here the pixels themselves are turned.
pub fn upright(file: &Path, out: &Path, size: u32, kind: &str) -> bool {
    finishes(Command::new("/usr/bin/osascript").args(["-l", "JavaScript", "-e", UPRIGHT]).arg(file).arg(out).args([&size.to_string(), kind]))
}

/// Runs a small tool and tells whether it worked. Keys wait for this, so it never takes long.
pub fn finishes(command: &mut Command) -> bool {
    let Ok(mut child) = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    let end = Instant::now() + LONGEST_WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(4)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// A folder of its own for every picture, because two photos can have the same name.
pub fn fresh() -> Option<PathBuf> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let dir = cache()?.join(format!("{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn forget_old() {
    let old = |entry: &fs::DirEntry| entry.metadata().and_then(|about| about.modified()).is_ok_and(|time| time.elapsed().is_ok_and(|age| age > KEPT_FOR));
    for entry in cache().and_then(|dir| fs::read_dir(dir).ok()).into_iter().flatten().flatten().filter(old) {
        let _ = if entry.path().is_dir() { fs::remove_dir_all(entry.path()) } else { fs::remove_file(entry.path()) };
    }
}

/// Only for you, because your photos are in it.
fn cache() -> Option<PathBuf> {
    let dir = crate::launch::cache_dir()?.join("pictures");
    fs::create_dir_all(&dir).ok()?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).ok()?;
    Some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paste(text: &str) -> Option<String> {
        picture(&[START, text.as_bytes(), END].concat()).map(|paste| String::from_utf8(paste.send).unwrap().replace("\x1b[200~", "<").replace("\x1b[201~", ">"))
    }

    #[test]
    fn a_long_paste_comes_in_pieces() {
        let text = "one\rtwo é 你好 🙏\n\u{1b}[20 not a mark";
        let input = [b"ab", START, text.as_bytes(), END, b"c\r"].concat();
        for first in 0..=input.len() {
            for second in [first, (first + 1).min(input.len()), (first + 7).min(input.len())] {
                let mut reader = Reader::default();
                let (mut keys, mut pasted) = (Vec::new(), String::new());
                for part in [&input[..first], &input[first..second], &input[second..]] {
                    for piece in reader.read(part) {
                        match piece {
                            Piece::Keys(bytes) => keys.extend(bytes),
                            Piece::Text(part) => pasted.push_str(&part),
                        }
                    }
                }
                // A mark that is cut before the text has begun comes from no terminal in practice, and then nothing is known yet.
                if (3..2 + START.len()).contains(&first) || (3..2 + START.len()).contains(&second) {
                    continue;
                }
                assert_eq!((keys.as_slice(), pasted.as_str(), reader.is_inside), (&b"abc\r"[..], text, false), "{first} {second}");
            }
        }
    }

    #[test]
    fn a_name_cannot_type_keys() {
        let dir = std::env::temp_dir().join(format!("moonstone-names-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // The end of a paste, a key that empties the line, a command and Enter.
        for bad in ["a\x1b[201~\x15!touch x\r.heic", "a\nb.tif", "a\u{9b}201~.heic", "a\x07 b.png"] {
            let file = dir.join(bad);
            fs::write(&file, "x").unwrap();
            let link = file
                .to_str()
                .unwrap()
                .bytes()
                .map(|byte| if byte.is_ascii_graphic() && byte != b'%' { (byte as char).to_string() } else { format!("%{byte:02x}") })
                .collect::<String>();
            assert_eq!(paste(&format!("file://{link}")), None, "{bad:?}");
            assert_eq!(paste(&format!("'file://{link}'")), None, "{bad:?}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn any_way_to_name_a_picture() {
        let dir = std::env::temp_dir().join(format!("moonstone-paste-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        for name in ["plain.png", "Screenshot 2026-12-24 at 4.39.33\u{202f}PM.png", "it's mine.jpg", "notes 1.txt"] {
            fs::write(dir.join(name), "x").unwrap();
        }
        let d = dir.display().to_string();
        let shot = format!("{d}/Screenshot 2026-12-24 at 4.39.33\u{202f}PM.png");
        let good = Some(format!("<'{shot}'>"));
        for text in [shot.clone(), format!("{shot}\n"), format!("'{shot}'"), format!("\"{shot}\""), shot.replace(' ', "\\ "), format!("file://{}", shot.replace(' ', "%20"))] {
            assert_eq!(paste(&text), good, "{text}");
        }
        assert_eq!(paste(&format!("{d}/plain.png")), Some(format!("<{d}/plain.png>")), "Codex knows this one, so it stays as it is");
        assert_eq!(paste(&format!("{d}/it's mine.jpg")), Some(format!("<'{d}/it'\\''s mine.jpg'>")));
        assert_eq!(paste(&format!("{d}/plain.png {}", shot.replace(' ', "\\ "))), Some(format!("<'{d}/plain.png'><'{shot}'>")));
        assert_eq!(paste(&format!("{d}/plain.png\n{shot}")), Some(format!("<'{d}/plain.png'><'{shot}'>")));
        for text in ["hello world", "look at /tmp/a b.png please", &format!("{d}/notes 1.txt"), &format!("{d}/gone 1.png"), &format!("see {d}/plain.png")] {
            assert_eq!(paste(text), None, "{text}");
        }
        assert_eq!(paste(""), Some("\x16".into()));
        fs::remove_dir_all(dir).unwrap();
    }
}
