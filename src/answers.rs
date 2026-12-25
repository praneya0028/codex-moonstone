//! Takes the terminal's answers to our own color questions out of the input. Codex would read them as typed text.
//! An answer looks like `ESC ] 11 ; rgb:2424/2727/2e2e ESC \` and can arrive in pieces, between keys and in the middle of a paste.

const HEAD: &[u8] = b"\x1b]1?;rgb:";
/// So much of it could still be something you typed.
const UNSURE: usize = 4;
const ESCAPE_MS: i64 = 25;
const GIVE_UP_MS: i64 = 2000;

#[derive(Default)]
pub struct Answers {
    /// How many answers to our questions are still to come.
    pub expected: usize,
    half: Vec<u8>,
    pub due: Option<i64>,
}

impl Answers {
    /// Splits the input into what goes on to Codex and the whole answers in it. `codex` says that Codex is waiting for answers too.
    pub fn split(&mut self, input: &[u8], codex: bool, now: i64) -> (Vec<u8>, Vec<Vec<u8>>) {
        if self.expected == 0 && !codex && self.half.is_empty() {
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
                if byte == 7 || self.half.ends_with(b"\x1b\\") {
                    answers.push(std::mem::take(&mut self.half));
                }
            } else if self.half.len() <= UNSURE {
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
        self.due = (!self.half.is_empty()).then_some(now + if self.half.len() == 1 { ESCAPE_MS } else { GIVE_UP_MS });
        (rest, answers)
    }

    fn fits(&self, byte: u8) -> bool {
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
