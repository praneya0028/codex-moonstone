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

/// One mouse report, `ESC [ < button ; column ; row M`, counted from zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouse {
    button: u16,
    down: bool,
    pub x: usize,
    pub y: usize,
}

impl Mouse {
    pub fn is_left_down(&self) -> bool {
        self.button == 0 && self.down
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

/// Enter on its own, without modifiers.
pub fn is_enter(input: &[u8]) -> bool {
    matches!(input, b"\r" | b"\x1b[13u" | b"\x1b[13;1u" | b"\x1b[13;1:1u")
}

/// Ctrl+K, which opens the deck.
pub fn is_deck(input: &[u8]) -> bool {
    matches!(input, b"\x0b" | b"\x1b[107;5u" | b"\x1b[107;5:1u")
}

/// Ctrl+C on its own.
pub fn is_interrupt(input: &[u8]) -> bool {
    matches!(input, b"\x03" | b"\x1b[99;5u" | b"\x1b[99;5:1u")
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
