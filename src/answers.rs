//! Takes the terminal's answers to our own questions out of the input. Codex would read them as typed text. The colors look like
//! `ESC ] 11 ; rgb:2424/2727/2e2e ESC \`, the place of the cursor like `ESC [ ? 12 ; 40 R`, a window that shows pictures like
//! `ESC _ G i=1837000001 ; OK ESC \`. They can arrive in pieces, between keys and in the middle of a paste.

const HEAD: &[u8] = b"\x1b]1?;rgb:";
/// Codex asks about pictures too, with other numbers.
pub const SIGHT: &str = "\x1b_Gi=1837";
/// So much of it could still be something you typed.
const UNSURE: usize = 4;
const ESCAPE_MS: i64 = 25;
const GIVE_UP_MS: i64 = 2000;

#[derive(Default)]
pub struct Answers {
    /// How many answers to our questions are still to come.
    pub expected: usize,
    /// We have asked where the cursor is.
    pub place: bool,
    /// We have asked whether pictures are shown.
    pub sight: bool,
    half: Vec<u8>,
    pub due: Option<i64>,
}

impl Answers {
    /// Splits the input into what goes on to Codex and the whole answers in it. `codex` says that Codex is waiting for answers too.
    pub fn split(&mut self, input: &[u8], codex: bool, now: i64) -> (Vec<u8>, Vec<Vec<u8>>) {
        // An answer can come late, when nobody waits for it any more.
        let is_late = input.windows(3).any(|part| part == b"\x1b[?" || part == b"\x1b_G");
        if self.expected == 0 && !self.place && !self.sight && !codex && self.half.is_empty() && !is_late {
            return (input.into(), Vec::new());
        }
        let (mut rest, mut answers) = (Vec::with_capacity(input.len()), Vec::new());
        for &byte in input {
            if self.half.is_empty() {
                if byte == 0x1b {
                    self.half.push(byte);
                } else {
                    rest.push(byte);
                }
            } else if self.fits(byte) {
                self.half.push(byte);
                if byte == 7 || self.half.ends_with(b"\x1b\\") || (byte == b'R' && self.half[1] == b'[') {
                    answers.push(std::mem::take(&mut self.half));
                }
            } else if self.half.len() <= UNSURE || self.half[1] != b']' {
                rest.append(&mut self.half);
                if byte == 0x1b {
                    self.half.push(byte);
                } else {
                    rest.push(byte);
                }
            } else {
                // A key pressed between two pieces of an answer.
                rest.push(byte);
            }
        }
        self.due = (!self.half.is_empty()).then_some(now + if self.half.len() <= 2 { ESCAPE_MS } else { GIVE_UP_MS });
        (rest, answers)
    }

    fn fits(&self, byte: u8) -> bool {
        if self.half.get(1).unwrap_or(&byte) == &b'[' {
            return match self.half.len() {
                1 => true,
                2 => byte == b'?',
                _ => byte.is_ascii_digit() || matches!(byte, b';' | b'R'),
            };
        }
        if self.half.get(1).unwrap_or(&byte) == &b'_' {
            return match SIGHT.as_bytes().get(self.half.len()) {
                Some(expected) => byte == *expected,
                None if self.half.ends_with(b"\x1b") => byte == b'\\',
                None => matches!(byte, b' '..=b'~' | 0x1b),
            };
        }
        match HEAD.get(self.half.len()) {
            Some(b'?') => matches!(byte, b'0' | b'1'),
            Some(expected) => byte == *expected,
            None if self.half.ends_with(b"\x1b") => byte == b'\\',
            None => byte.is_ascii_hexdigit() || matches!(byte, b'/' | 7 | 0x1b),
        }
    }

    /// The rest did not come. What could be a key goes on, half an answer does not.
    pub fn give_up(&mut self) -> Vec<u8> {
        self.due = None;
        let half = std::mem::take(&mut self.half);
        if half.len() <= UNSURE { half } else { Vec::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACK: &[u8] = b"\x1b]11;rgb:2424/2727/2e2e\x1b\\";
    const FRONT: &[u8] = b"\x1b]10;rgb:ffff/ffff/ffff\x07";

    /// Cuts the input at every possible place. Nothing typed is lost or changed, and no part of an answer gets through.
    #[test]
    fn keys_and_answers_never_mix() {
        for typed in [&b"abc"[..], b"\x1b[200~one\rtwo\x1b[201~", b"\x1b[A\x1bOB\x1b[<0;1;1M", b"\x1b\x1b[27u", "é 🙏".as_bytes()] {
            for place in 0..=typed.len() {
                // An answer never comes inside another sequence.
                if typed[..place].iter().rposition(|byte| *byte == 0x1b).is_some_and(|start| typed[start..place].len() < 4 && place > 0 && typed.len() > 3)
                    || std::str::from_utf8(&typed[..place]).is_err()
                {
                    continue;
                }
                let input = [&typed[..place], BACK, FRONT, &typed[place..]].concat();
                for cut in 0..=input.len() {
                    let mut answers = Answers { expected: 2, ..Answers::default() };
                    let (mut rest, mut found) = answers.split(&input[..cut], false, 0);
                    let (more, others) = answers.split(&input[cut..], false, 0);
                    rest.extend(more);
                    rest.extend(answers.give_up());
                    found.extend(others);
                    assert_eq!(String::from_utf8_lossy(&rest), String::from_utf8_lossy(typed), "{place} {cut}");
                    assert_eq!(found, [BACK.to_vec(), FRONT.to_vec()]);
                }
            }
        }
    }

    #[test]
    fn the_place_of_the_cursor_is_not_typed() {
        for typed in [&b"abc"[..], b"\x1b[A\x1b[<0;1;1M", b"\x1b[?1u", b"\x1b[?62;4c", b"\x1b[?2026;2$y12;3R", b"\x1b[?25h"] {
            for cut in 0..=typed.len() + 9 {
                let input = [typed, b"\x1b[?12;40R"].concat();
                let mut answers = Answers { place: true, ..Answers::default() };
                let (mut rest, mut found) = answers.split(&input[..cut.min(input.len())], false, 0);
                let (more, others) = answers.split(&input[cut.min(input.len())..], false, 0);
                rest.extend(more);
                found.extend(others);
                assert_eq!((rest.as_slice(), found), (typed, vec![b"\x1b[?12;40R".to_vec()]), "{cut}");
            }
        }
        // Late it is still not typed.
        assert_eq!(Answers::default().split(b"a\x1b[?12;40;1Rb", false, 0).0, b"ab");
        // Codex's own question has another answer.
        let mut answers = Answers { place: true, ..Answers::default() };
        assert_eq!(answers.split(b"\x1b[12;40R", false, 0).0, b"\x1b[12;40R");
    }

    #[test]
    fn a_window_that_shows_pictures_is_not_typed() {
        let answer = format!("{SIGHT}000012;OK\x1b\\").into_bytes();
        // The answer to Codex's own question has another number and goes on to it.
        for typed in [&b"abc"[..], b"\x1b[A\x1b[<0;1;1M", b"\x1b_Gi=31;OK\x1b\\", "é 🙏".as_bytes()] {
            for cut in 0..=typed.len() + answer.len() {
                let input = [typed, &answer].concat();
                let mut answers = Answers { sight: true, ..Answers::default() };
                let (mut rest, mut found) = answers.split(&input[..cut], false, 0);
                let (more, others) = answers.split(&input[cut..], false, 0);
                rest.extend(more);
                found.extend(others);
                assert_eq!((rest.as_slice(), found), (typed, vec![answer.clone()]), "{cut}");
            }
        }
        assert_eq!(Answers::default().split(&[b"a", &answer[..], b"b"].concat(), false, 0).0, b"ab");
        // Alt and _ only waits a moment.
        let mut answers = Answers { sight: true, ..Answers::default() };
        assert_eq!(answers.split(b"\x1b_", false, 100).0, b"");
        assert_eq!((answers.due, answers.give_up()), (Some(100 + ESCAPE_MS), b"\x1b_".to_vec()));
    }

    #[test]
    fn real_escapes_only_wait_a_moment() {
        let mut answers = Answers { expected: 2, ..Answers::default() };
        assert_eq!(answers.split(b"\x1b", false, 100).0, b"");
        assert_eq!(answers.due, Some(100 + ESCAPE_MS));
        assert_eq!(answers.give_up(), b"\x1b");
        // A letter between two pieces passes.
        assert_eq!(answers.split(b"\x1b]11;rgb:24", false, 200).0, b"");
        assert_eq!(answers.split(b"Z", false, 210).0, b"Z");
        assert_eq!(answers.split(b"24/2727/2e2e\x1b\\", false, 220).1, [BACK.to_vec()]);
        // Without a question nothing is even looked at.
        answers.expected = 0;
        assert_eq!(answers.split(b"\x1b", false, 300).0, b"\x1b");
    }
}
