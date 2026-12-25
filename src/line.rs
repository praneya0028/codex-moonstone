//! Reads a row of the screen as text, one character per column.

#[derive(Clone, Copy)]
pub struct Line<'a>(pub &'a [char]);

impl<'a> Line<'a> {
    pub fn at(&self, x: usize) -> char {
        self.0.get(x).copied().unwrap_or(' ')
    }

    pub fn is_blank(&self) -> bool {
        self.0.iter().all(|ch| ch.is_whitespace())
    }

    /// Columns up to the last visible character.
    pub fn end(&self) -> usize {
        self.0.iter().rposition(|ch| !ch.is_whitespace()).map_or(0, |x| x + 1)
    }

    pub fn from(&self, x: usize) -> Line<'a> {
        Line(&self.0[x.min(self.0.len())..])
    }

    pub fn slice(&self, from: usize, to: usize) -> Line<'a> {
        let to = to.min(self.0.len());
        Line(&self.0[from.min(to)..to])
    }

    pub fn starts(&self, text: &str) -> bool {
        text.chars().enumerate().all(|(x, ch)| self.0.get(x) == Some(&ch))
    }

    /// The rest of the line after a word, when it starts with that word.
    pub fn after(&self, text: &str) -> Option<Line<'a>> {
        self.starts(text).then(|| self.from(text.chars().count()))
    }

    pub fn find(&self, text: &str) -> Option<usize> {
        (0..self.0.len()).find(|&x| self.from(x).starts(text))
    }

    pub fn has(&self, text: &str) -> bool {
        self.find(text).is_some()
    }

    /// Like `has`, but only as a separate word.
    pub fn has_word(&self, text: &str) -> bool {
        let size = text.chars().count();
        (0..self.0.len()).any(|x| self.from(x).starts(text) && (x == 0 || !is_word(self.at(x - 1))) && !is_word(self.at(x + size)))
    }

    pub fn starts_word(&self, text: &str) -> bool {
        self.starts(text) && !is_word(self.at(text.chars().count()))
    }

    pub fn spaces(&self) -> usize {
        self.0.iter().take_while(|ch| **ch == ' ').count()
    }

    pub fn digits(&self) -> usize {
        self.0.iter().take_while(|ch| ch.is_ascii_digit()).count()
    }

    pub fn text(&self) -> String {
        self.0.iter().filter(|ch| **ch != '\u{200b}').collect()
    }

    pub fn trimmed(&self) -> String {
        self.text().trim().to_string()
    }
}

pub fn is_word(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// The length of a duration such as `<1s`, `42s` or `1h 02m 03s`, or zero.
pub fn duration(line: Line) -> usize {
    if line.starts("<1s") {
        return 3;
    }
    let mut end = 0;
    loop {
        let from = if end == 0 { 0 } else { end + 1 };
        let digits = line.from(from).digits();
        if digits == 0 || (end > 0 && line.at(end) != ' ') || !matches!(line.at(from + digits), 'h' | 'm' | 's') {
            return end;
        }
        end = from + digits + 1;
    }
}
