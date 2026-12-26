//! Colors for commands and code. It knows words, strings, numbers and comments, which is enough to read faster and never wrong enough to mislead.

use crate::color::{Color, Theme};
use crate::grid::{BOLD, Cell, ITALIC};

const KEYWORDS: [&str; 74] = [
    "abstract",
    "as",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "def",
    "default",
    "defer",
    "delete",
    "do",
    "elif",
    "else",
    "enum",
    "except",
    "export",
    "extends",
    "extern",
    "false",
    "final",
    "finally",
    "fn",
    "for",
    "foreach",
    "from",
    "func",
    "function",
    "go",
    "if",
    "impl",
    "implements",
    "import",
    "in",
    "interface",
    "is",
    "lambda",
    "let",
    "match",
    "mod",
    "move",
    "mut",
    "new",
    "nil",
    "none",
    "not",
    "null",
    "or",
    "package",
    "private",
    "protected",
    "pub",
    "public",
    "raise",
    "return",
    "self",
    "static",
    "struct",
    "super",
    "switch",
    "this",
    "throw",
    "trait",
    "true",
    "try",
    "type",
    "undefined",
    "use",
    "var",
    "while",
    "yield",
];

fn style(color: Color) -> Cell {
    Cell::default().fg(color)
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '-'
}

/// How far a quoted part goes, with its quotes.
fn quoted(text: &str) -> usize {
    let mut chars = text.char_indices();
    let Some((_, quote)) = chars.next() else { return 0 };
    let mut is_escaped = false;
    for (i, ch) in chars {
        if ch == quote && !is_escaped {
            return i + ch.len_utf8();
        }
        is_escaped = ch == '\\' && !is_escaped;
    }
    text.len()
}

/// A command as parts of one color each.
pub fn command<'a>(line: &'a str, theme: &Theme) -> Vec<(&'a str, Cell)> {
    let palette = &theme.palette;
    let mut parts = Vec::new();
    let (mut rest, mut is_start) = (line, true);
    while let Some(ch) = rest.chars().next() {
        let size = |stop: &dyn Fn(char) -> bool| rest.char_indices().find(|(i, ch)| *i > 0 && stop(*ch)).map_or(rest.len(), |(i, _)| i);
        let (count, cell) = match ch {
            ' ' => (size(&|ch| ch != ' '), Cell::default()),
            '"' | '\'' | '`' => (quoted(rest), style(palette.good)),
            '|' | '&' | ';' | '(' | ')' | '{' | '}' => (size(&|ch| !"|&;(){}".contains(ch)), style(palette.menu)),
            '<' | '>' => (size(&|ch| !"<>&".contains(ch)), style(palette.menu)),
            '$' => (size(&|ch| !is_word(ch) && ch != '{' && ch != '}'), style(palette.code)),
            _ => {
                let end = size(&|ch| " \"'`|&;(){}<>$".contains(ch));
                let word = &rest[..end];
                let cell = match () {
                    _ if word.starts_with('-') && !is_start => style(palette.soft),
                    // `NAME=value node x.js`
                    _ if is_start && word.contains('=') => style(palette.soft),
                    _ if is_start => Cell::default().at(BOLD),
                    _ => Cell::default(),
                };
                is_start = is_start && word.contains('=') || ["do", "then", "else", "sudo", "time", "xargs", "exec"].contains(&word);
                (end, cell)
            }
        };
        is_start |= matches!(ch, '|' | '&' | ';' | '(' | '{');
        parts.push((&rest[..count], cell));
        rest = &rest[count..];
    }
    parts
}

/// A line of a file as parts of one color each.
pub fn code<'a>(line: &'a str, file: &str, theme: &Theme) -> Vec<(&'a str, Cell)> {
    let palette = &theme.palette;
    let kind = file.rsplit('.').next().unwrap_or_default();
    if matches!(kind, "md" | "txt" | "csv" | "log" | "lock") {
        return vec![(line, Cell::default())];
    }
    let is_hash = matches!(kind, "py" | "rb" | "sh" | "zsh" | "bash" | "toml" | "yml" | "yaml" | "ini" | "conf" | "env" | "pl" | "r") || !file.contains('.');
    let is_dash = matches!(kind, "sql" | "lua" | "hs");
    let is_comment = |rest: &str, before: &str| {
        let is_free = before.trim_end().len() < before.len() || before.is_empty();
        rest.starts_with("//") && is_free
            || rest.starts_with("/*")
            || rest.starts_with("<!--")
            || (is_hash && is_free && rest.starts_with('#'))
            || (is_dash && rest.starts_with("--"))
    };
    let mut parts = Vec::new();
    let trimmed = line.trim_start();
    if trimmed.starts_with("* ") || trimmed == "*" || trimmed.starts_with("*/") {
        return vec![(line, style(palette.soft).at(ITALIC))];
    }
    let mut at = 0;
    while let Some(ch) = line[at..].chars().next() {
        let rest = &line[at..];
        let size = |stop: &dyn Fn(char) -> bool| rest.char_indices().find(|(i, ch)| *i > 0 && stop(*ch)).map_or(rest.len(), |(i, _)| i);
        let (count, cell) = match ch {
            _ if is_comment(rest, &line[..at]) => (rest.find("*/").map_or(rest.len(), |end| end + 2), style(palette.soft).at(ITALIC)),
            '"' | '`' => (quoted(rest), style(palette.good)),
            // In prose and in Rust it is often something else than the start of a string.
            '\'' if rest[1..].contains('\'') => (quoted(rest), style(palette.good)),
            _ if ch.is_ascii_digit() => (size(&|ch| !ch.is_ascii_alphanumeric() && ch != '.' && ch != '%'), style(palette.amber_or_code())),
            _ if ch.is_alphabetic() || ch == '_' => {
                let end = size(&|ch| !ch.is_alphanumeric() && ch != '_' && ch != '-');
                let end = if rest[..end].contains('-') && !["css", "scss", "less", "html"].contains(&kind) { size(&|ch| !ch.is_alphanumeric() && ch != '_') } else { end };
                (end, if KEYWORDS.binary_search(&&rest[..end]).is_ok() { style(palette.menu) } else { Cell::default() })
            }
            _ => (size(&|ch| ch.is_alphanumeric() || "_\"'`/#<-".contains(ch)), Cell::default()),
        };
        parts.push((&rest[..count], cell));
        at += count;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_every_letter() {
        let theme = Theme::named("moonlight");
        let lines = [
            "",
            "FOO=1 rg -n 'a b' \"x\\\"y\" src | head -5 && echo $HOME > /tmp/x; (ls)",
            "नमस्ते 'open 🙏",
            "const x = 'a' // done",
            "let c = '\\''; /* x */ y",
            "#1 - 2.5px",
            "it's",
            "a-b-c 'é' <-",
            "'",
        ];
        for line in lines {
            for file in ["a.rs", "a.css", "a.py", "Makefile", "é", "a.md", "नया.rs", "日本.c", "café.py", ""] {
                assert_eq!(code(line, file, &theme).iter().map(|part| part.0).collect::<String>(), line);
            }
            assert_eq!(command(line, &theme).iter().map(|part| part.0).collect::<String>(), line);
        }
        assert!(KEYWORDS.is_sorted());
        let bold: Vec<&str> = command(lines[1], &theme).into_iter().filter(|part| part.1.has(BOLD)).map(|part| part.0).collect();
        assert_eq!(bold, ["rg", "head", "echo", "ls"]);
    }
}
