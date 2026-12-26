//! Recognises a few keys. Everything else is Codex's business.

/// Splits input into the escape sequences and characters it is made of.
pub fn parts(mut input: &[u8]) -> Vec<&[u8]> {
    let mut parts = Vec::new();
    while !input.is_empty() {
        let (part, rest) = input.split_at(first(input));
        parts.push(part);
        input = rest;
    }
    parts
}

fn first(input: &[u8]) -> usize {
    match input {
        [0x1b, b'[', rest @ ..] => rest.iter().position(|byte| (0x40..=0x7e).contains(byte)).map_or(input.len(), |end| end + 3),
        [0x1b, b'O', _, ..] => 3,
        [0x1b, b']', rest @ ..] => {
            let bell = rest.iter().position(|&byte| byte == 7).map(|end| end + 3);
            let string = rest.windows(2).position(|pair| pair == b"\x1b\\").map(|end| end + 4);
            bell.into_iter().chain(string).min().unwrap_or(input.len())
        }
        _ => 1,
    }
}

/// `ESC [ 1 ; 1 : 3 A` split into its numbers and last letter.
fn csi(part: &[u8]) -> Option<(&[u8], u8)> {
    let rest = part.strip_prefix(b"\x1b[")?;
    let (&last, body) = rest.split_last()?;
    Some((body, last))
}

/// An arrow without modifiers, pressed or held, in any of the ways terminals send it.
pub fn is_arrow(input: &[u8], letter: u8) -> bool {
    !input.is_empty()
        && parts(input).iter().all(|part| match part {
            [0x1b, b'O', last] => *last == letter,
            _ => csi(part).is_some_and(|(body, last)| last == letter && matches!(body, b"" | b"1;1" | b"1;1:1" | b"1;1:2" | b"1;1:3")),
        })
}

/// Page Up or Page Down, pressed or held, in any of the ways terminals send it. Returns whether it is up.
pub fn page(part: &[u8]) -> Option<bool> {
    let (body, last) = csi(part)?;
    let is_plain = |body: &[u8]| matches!(body, b"" | b";1" | b";1:1" | b";1:2");
    match (body.split_first()?, last) {
        ((b'5', rest), b'~') if is_plain(rest) => Some(true),
        ((b'6', rest), b'~') if is_plain(rest) => Some(false),
        _ => None,
    }
}

/// One mouse report, `ESC [ < button ; column ; row M`, counted from zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouse {
    button: u16,
    down: bool,
    pub x: usize,
    pub y: usize,
}

impl Mouse {
    fn report(&self, x: usize) -> Vec<u8> {
        format!("\x1b[<{};{};{}{}", self.button, x + 1, self.y + 1, if self.down { 'M' } else { 'm' }).into_bytes()
    }

    /// The wheel: up or down.
    pub fn wheel(&self) -> Option<bool> {
        (self.down && self.button & !28 >= 64 && self.button & 3 < 2).then_some(self.button & 1 == 0)
    }

    pub fn is_left_down(&self) -> bool {
        self.button == 0 && self.down
    }

    /// It moves with the left button held.
    pub fn is_drag(&self) -> bool {
        self.button & !28 == 32 && self.down
    }

    pub fn is_right_down(&self) -> bool {
        self.button == 2 && self.down
    }

    /// Any button was let go.
    pub fn is_up(&self) -> bool {
        !self.down
    }

    pub fn is_left_up(&self) -> bool {
        self.button == 0 && !self.down
    }
}

pub fn mouse(part: &[u8]) -> Option<Mouse> {
    let (body, last) = csi(part)?;
    let text = std::str::from_utf8(body.strip_prefix(b"<")?).ok()?;
    let mut numbers = text.split(';').map(str::parse);
    let mut next = || numbers.next()?.ok();
    let (button, x, y): (u16, u16, u16) = (next()?, next()?, next()?);
    matches!(last, b'M' | b'm').then_some(Mouse { button, down: last == b'M', x: (x as usize).checked_sub(1)?, y: (y as usize).checked_sub(1)? })
}

/// A mouse report for a program that knows fewer columns than the window has. Nothing is left of a click outside of them, but letting
/// go, dragging and the wheel still count at the edge.
pub fn within(part: &[u8], columns: std::ops::Range<usize>) -> Option<Vec<u8>> {
    let Some(mouse) = mouse(part).filter(|mouse| !columns.contains(&mouse.x)) else { return Some(part.into()) };
    let is_click = mouse.down && mouse.button < 32;
    (!is_click).then(|| mouse.report(mouse.x.clamp(columns.start, columns.end - 1)))
}

/// The same report for a program whose first column is this one.
pub fn from_column(part: &[u8], left: usize) -> Vec<u8> {
    mouse(part).map_or_else(|| part.into(), |mouse| mouse.report(mouse.x.saturating_sub(left)))
}

/// The same report for a program that has this row somewhere else.
pub fn at_row(part: &[u8], y: usize) -> Vec<u8> {
    mouse(part).map_or_else(|| part.into(), |mouse| Mouse { y, ..mouse }.report(mouse.x))
}

/// Where the cursor is, `ESC [ 12 ; 40 R`, for a program whose first column is this one.
pub fn place_from_column(part: &[u8], left: usize) -> Option<Vec<u8>> {
    let (row, column) = std::str::from_utf8(part.strip_prefix(b"\x1b[")?.strip_suffix(b"R")?).ok()?.split_once(';')?;
    Some(format!("\x1b[{};{}R", row.parse::<usize>().ok()?, column.parse::<usize>().ok()?.saturating_sub(left).max(1)).into_bytes())
}

/// Letting a key go, which some terminals report.
pub fn is_release(part: &[u8]) -> bool {
    csi(part).is_some_and(|(body, last)| body.ends_with(b":3") && !matches!(last, b'M' | b'm'))
}

/// Mouse moves, focus changes, color answers and other things a terminal says by itself.
pub fn is_report(input: &[u8]) -> bool {
    !input.is_empty()
        && parts(input).iter().all(|part| {
            part.starts_with(b"\x1b]")
                || csi(part).is_some_and(|(body, last)| match last {
                    b'M' | b'm' => body.starts_with(b"<"),
                    b'I' | b'O' => body.is_empty(),
                    _ => body.starts_with(b"?") && last.is_ascii_lowercase(),
                })
        })
}

/// Only reports and key releases, so nobody has pressed anything.
pub fn is_passive(input: &[u8]) -> bool {
    !input.is_empty() && parts(input).iter().all(|part| is_report(part) || is_release(part))
}

/// Like `parts`, with every letter in one piece, however many bytes it has.
pub fn letters(input: &[u8]) -> Vec<&[u8]> {
    let mut letters: Vec<&[u8]> = Vec::new();
    let (mut from, mut to) = (0, 0);
    for part in parts(input) {
        let goes_on = matches!(part, [0x80..=0xbf]) && input[from..to].first().is_some_and(|byte| *byte >= 0xc0);
        if goes_on {
            letters.pop();
        } else {
            from = to;
        }
        to += part.len();
        letters.push(&input[from..to]);
    }
    letters
}

/// Reports, key releases and left or right: none of them change the text.
pub fn is_quiet(input: &[u8]) -> bool {
    !input.is_empty()
        && parts(input).iter().all(|part| {
            is_report(part)
                || matches!(part, [0x1b, b'[' | b'O', b'C' | b'D' | b'H' | b'F'])
                || csi(part).is_some_and(|(body, last)| body.ends_with(b":3") && (last.is_ascii_uppercase() || matches!(last, b'u' | b'~')))
        })
}

/// How many times space was pressed or repeated in this input, or nothing when there is any other key in it.
pub fn spaces(input: &[u8]) -> Option<usize> {
    let parts = parts(input);
    let space = |part: &&[u8]| {
        **part == *b" " || csi(part).is_some_and(|(body, last)| last == b'u' && matches!(body, b"32" | b"32;" | b"32;1" | b"32;1:1" | b"32;1:2" | b"32;:1" | b"32;:2"))
    };
    (!parts.is_empty() && parts.iter().all(space)).then_some(parts.len())
}

/// Esc on its own, in any of the ways terminals send it. Letting it go may come along in the same read.
pub fn is_escape(input: &[u8]) -> bool {
    let pressed = |part: &&[u8]| matches!(*part, b"\x1b" | b"\x1b[27u" | b"\x1b[27;1u" | b"\x1b[27;1:1u" | b"\x1b[27;1:2u");
    let parts = parts(input);
    parts.iter().any(pressed) && parts.iter().all(|part| pressed(part) || *part == b"\x1b[27;1:3u")
}

/// One press of a key, in any of the ways terminals send it. Letting it go may come along in the same read.
fn is_press(input: &[u8], plain: &[u8], code: &str, modifier: &str) -> bool {
    let pressed = |part: &[u8]| {
        let Some((body, b'u')) = csi(part) else { return part == plain };
        let mut fields = std::str::from_utf8(body).unwrap_or_default().split(';');
        let key = fields.next().unwrap_or_default().split(':').next();
        let mut event = fields.next().unwrap_or_default().split(':');
        let held = event.next().filter(|held| !held.is_empty()).unwrap_or("1");
        key == Some(code) && held == modifier && event.next() != Some("3")
    };
    let parts = parts(input);
    parts.iter().filter(|part| pressed(part)).count() == 1 && parts.iter().all(|part| pressed(part) || is_release(part))
}

/// Enter on its own, without modifiers.
pub fn is_enter(input: &[u8]) -> bool {
    is_press(input, b"\r", "13", "1")
}

/// Ctrl+K, which opens the deck.
pub fn is_deck(input: &[u8]) -> bool {
    is_press(input, b"\x0b", "107", "5")
}

/// Ctrl+\, which closes and opens the right side.
pub fn is_panel(input: &[u8]) -> bool {
    is_press(input, b"\x1c", "92", "5")
}

/// Ctrl and a letter on its own.
pub fn is_ctrl(input: &[u8], letter: u8) -> bool {
    is_press(input, &[letter & 0x1f], &letter.to_string(), "5")
}

/// Ctrl+C on its own.
pub fn is_interrupt(input: &[u8]) -> bool {
    is_press(input, b"\x03", "99", "5")
}

/// Ctrl+Z, anywhere in what was typed.
pub fn has_suspend(input: &[u8]) -> bool {
    parts(input).iter().any(|part| *part == [0x1a] || (part.starts_with(b"\x1b[122;5") && !part.ends_with(b":3u")))
}

/// How many arrows are in this input. A mouse wheel can send several at once.
pub fn count(input: &[u8]) -> usize {
    parts(input).iter().filter(|part| !part.ends_with(b":3A") && !part.ends_with(b":3B")).count()
}

pub fn is_space_release(input: &[u8]) -> bool {
    parts(input).iter().any(|part| matches!(*part, b"\x1b[32;1:3u" | b"\x1b[32;:3u"))
}

/// Pasted text can never be read as key presses.
pub fn paste(text: &str, send: &mut Vec<u8>) {
    send.extend_from_slice(b"\x1b[200~");
    send.extend_from_slice(text.as_bytes());
    send.extend_from_slice(b"\x1b[201~");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_in_every_spelling() {
        for up in [&b"\x1b[A"[..], b"\x1bOA", b"\x1b[1;1:1A", b"\x1b[A\x1b[A", b"\x1b[A\x1b[1;1:3A"] {
            assert!(is_arrow(up, b'A'), "{up:?}");
        }
        assert_eq!([&b"\x1b[5~"[..], b"\x1b[6;1:2~", b"\x1b[5;5~", b"\x1b[5;1:3~", b"\x1b[~", b"5"].map(page), [Some(true), Some(false), None, None, None, None]);
        for other in [&b"\x1b[1;5A"[..], b"\x1b[B", b"a", b"\x1b[Aa", b""] {
            assert!(!is_arrow(other, b'A'), "{other:?}");
        }
    }

    #[test]
    fn reports_are_not_typing() {
        for quiet in [&b"\x1b[<64;10;5M"[..], b"\x1b[I", b"\x1b]11;rgb:24/27/2e\x1b\\", b"\x1b[?1;2c", b"\x1b[97;1:3u", b"\x1b[D"] {
            assert!(is_quiet(quiet), "{quiet:?}");
        }
        for typing in [&b"a"[..], b"\r", b"\x1b[3~", b"\x1b[1;5C", b"\x1b[200~x\x1b[201~", b"\x1b"] {
            assert!(!is_quiet(typing), "{typing:?}");
        }
    }

    #[test]
    fn held_space() {
        assert_eq!(spaces(b"   "), Some(3));
        assert_eq!(spaces(b"\x1b[32;1:2u"), Some(1));
        assert_eq!(spaces(b" a"), None);
        assert!(is_space_release(b"\x1b[32;1:3u"));
    }

    #[test]
    fn clicks_next_to_codex_are_not_for_it() {
        let within = |part: &str| within(part.as_bytes(), 0..100).map(|part| String::from_utf8(part).unwrap());
        assert_eq!(within("\x1b[<0;100;5M").as_deref(), Some("\x1b[<0;100;5M"));
        assert_eq!(within("\x1b[<0;101;5M"), None);
        // A selection that ends outside, and the wheel.
        assert_eq!(within("\x1b[<0;140;5m").as_deref(), Some("\x1b[<0;100;5m"));
        assert_eq!((within("\x1b[<32;140;5M").as_deref(), within("\x1b[<65;140;5M").as_deref()), (Some("\x1b[<32;100;5M"), Some("\x1b[<65;100;5M")));
        assert_eq!(within("a").as_deref(), Some("a"));
        // With something on its left as well.
        assert_eq!(super::within(b"\x1b[<0;5;5M", 36..100), None);
        assert_eq!((from_column(b"\x1b[<0;40;5M", 36), from_column(b"x", 36)), (b"\x1b[<0;4;5M".to_vec(), b"x".to_vec()));
        assert_eq!((place_from_column(b"\x1b[12;40R", 36), place_from_column(b"\x1bOR", 36)), (Some(b"\x1b[12;4R".to_vec()), None));
        assert_eq!([0, 64, 65, 66, 68].map(|button| mouse(format!("\x1b[<{button};4;5M").as_bytes()).unwrap().wheel()), [None, Some(true), Some(false), None, Some(true)]);
    }

    #[test]
    fn letters_stay_whole() {
        let text = "aé你🙏\x1b[Aन".as_bytes();
        let whole: Vec<String> = letters(text).into_iter().map(|part| String::from_utf8(part.into()).unwrap()).collect();
        assert_eq!(whole, ["a", "é", "你", "🙏", "\x1b[A", "न"]);
    }

    #[test]
    fn enter_in_every_spelling() {
        for enter in [&b"\r"[..], b"\r\x1b[13;1:3u", b"\x1b[13u", b"\x1b[13;1u", b"\x1b[13;1:1u\x1b[13;1:3u", b"\x1b[13;;13u"] {
            assert!(is_enter(enter), "{enter:?}");
        }
        for other in [&b"\x1b[13;1:3u"[..], b"\x1b[13;2u", b"a\r", b"\r\r", b"\n", b""] {
            assert!(!is_enter(other), "{other:?}");
        }
        assert!(is_deck(b"\x0b\x1b[107;5:3u") && is_deck(b"\x1b[107;5:1u") && !is_deck(b"k") && !is_deck(b"\x1b[107u"));
        assert!(is_interrupt(b"\x03") && is_interrupt(b"\x1b[99;5:1u\x1b[99;5:3u") && !is_interrupt(b"\x1b[99;5:3u"));
    }

    #[test]
    fn escape_and_suspend() {
        for esc in [&b"\x1b"[..], b"\x1b[27u", b"\x1b[27;1:1u", b"\x1b[27u\x1b[27;1:3u"] {
            assert!(is_escape(esc), "{esc:?}");
        }
        for other in [&b"\x1b[27;1:3u"[..], b"\x1b[A", b"\x1b\x1b[A", b"a", b""] {
            assert!(!is_escape(other), "{other:?}");
        }
        // Letting Ctrl+Z go is not another key.
        assert!(is_passive(b"\x1b[27;1:3u") && is_passive(b"\x1b[<35;5;28M\x1b[I") && !is_passive(b"\x1b[D") && !is_passive(b"\x1b[27u\x1b[27;1:3u"));
        assert!(is_quiet(b"\x1b[122;5:3u") && is_quiet(b"\x1b[57442;5:3u"));
        assert!(has_suspend(b"a\x1a") && has_suspend(b"\x1b[122;5u") && !has_suspend(b"\x1b[122;5:3u") && !has_suspend(b"z"));
    }
}
