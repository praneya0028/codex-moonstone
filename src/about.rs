//! What a file or a folder is for, in plain words. It comes from what somebody has written there: the first comment, the README or the
//! names inside. Only a few folder names that mean the same in every project have words of ours.

use crate::session::clean;

const LONGEST: usize = 160;
const NAMES: usize = 3;

/// Folders whose name says what they are, wherever you find them.
const FOLDERS: [(&[&str], &str); 40] = [
    (&["components"], "building blocks of the screens"),
    (&["ui"], "small building blocks: buttons, fields and the like"),
    (&["screens", "pages", "views"], "what people see"),
    (&["routes", "router", "routing", "navigation"], "the way from one screen to another"),
    (&["layouts", "layout"], "the frame around the screens"),
    (&["hooks"], "logic that screens share"),
    (&["contexts", "context", "providers"], "data that many screens share"),
    (&["store", "stores", "redux", "slices", "state"], "what the app remembers while it runs"),
    (&["api", "apis"], "requests and answers"),
    (&["services", "service"], "work behind the screens"),
    (&["server", "backend"], "runs on the server"),
    (&["worker", "workers"], "work in the background"),
    (&["jobs", "queue", "queues", "cron"], "work that runs later or again and again"),
    (&["controllers", "handlers"], "answers requests"),
    (&["middleware", "middlewares"], "runs before every request"),
    (&["models", "entities"], "the things it works with"),
    (&["db", "schema", "schemas", "prisma"], "how the data is stored"),
    (&["migrations"], "every change of the database, step by step"),
    (&["auth", "authentication"], "signing in and who may do what"),
    (&["utils", "util", "helpers"], "small helpers"),
    (&["lib", "libs", "shared", "common"], "code that many parts share"),
    (&["types", "typings", "interfaces"], "the shape of the data"),
    (&["constants"], "values that never change"),
    (&["config", "configs", "configuration"], "settings"),
    (&["styles", "style", "theme", "themes", "css"], "colors, sizes and fonts"),
    (&["assets", "images", "icons"], "pictures and icons"),
    (&["i18n", "locales", "locale", "translations", "lang"], "words in other languages"),
    (&["analytics", "tracking"], "what gets measured"),
    (&["features", "modules"], "one folder for every feature"),
    (&["packages", "apps"], "the parts of this project"),
    (&["public", "static"], "files that are sent as they are"),
    (&["animations"], "things that move"),
    (&["android"], "the part for Android"),
    (&["ios"], "the part for iPhone and iPad"),
    (&["examples", "example", "demo", "demos"], "examples"),
    (&["tests", "test", "__tests__", "spec", "specs", "e2e"], "checks that everything works"),
    (&["mocks", "__mocks__", "fixtures"], "made-up data for the tests"),
    (&["scripts", "bin", "tools"], "small programs for the people who work on it"),
    (&["docs", "doc"], "how it works, in words"),
    (&["workflows"], "what runs by itself after a push"),
];
/// Those from here on stand next to the project and not in it.
const BESIDE: usize = 34;

fn known(path: &str) -> Option<usize> {
    let name = path.rsplit('/').next()?.to_lowercase();
    FOLDERS.iter().position(|(names, _)| names.contains(&name.as_str()))
}

pub fn folder(path: &str) -> Option<&'static str> {
    known(path).map(|at| FOLDERS[at].1)
}

/// Tests, scripts, examples and documents.
pub fn is_beside(path: &str) -> bool {
    path.split('/').any(|part| known(part).is_some_and(|at| at >= BESIDE)) || {
        let name = path.rsplit('/').next().unwrap_or_default();
        [".test.", ".spec.", "_test.", ".stories."].iter().any(|sign| name.contains(sign))
    }
}

/// The first sentence, on one line.
fn sentence(text: &str) -> Option<String> {
    let text = clean(&text.split_whitespace().collect::<Vec<_>>().join(" "));
    let text = text.trim_start_matches(['*', '-', '=', '#', '/', ' ']);
    let end = [". ", "! ", "? "].iter().filter_map(|stop| text.find(stop)).min().unwrap_or(text.len());
    let first = text[..end].trim_end_matches(['.', ':', ' ', '-', '=', '*']);
    let first = if first.chars().count() > LONGEST { first.chars().take(LONGEST - 1).chain(['…']).collect() } else { first.to_string() };
    // One word is a name and no explanation.
    (first.split(' ').count() > 2).then_some(first)
}

/// Words for tools and lawyers, and code that somebody has switched off.
fn is_noise(text: &str) -> bool {
    let lower = text.to_lowercase();
    const SIGNS: [&str; 16] =
        ["eslint", "@ts-", "copyright", "license", "prettier", "istanbul", "biome", "generated", "@flow", "spdx", "noinspection", "todo", "fixme", "@jsx", "<reference", "pylint"];
    SIGNS.iter().any(|sign| lower.contains(sign)) || text.trim_end().ends_with([';', '{', '}', '>', ',', '(']) || text.contains(" = ") || text.contains("=>")
}

/// What the comment at the top of a file says.
pub fn comment(text: &str, language: &str) -> Option<String> {
    let line_marks: &[&str] = match language {
        "Python" | "Ruby" | "Shell" => &["#"],
        "SQL" => &["--"],
        "CSS" | "HTML" => &[],
        "Rust" => &["//!", "//"],
        _ => &["///", "//"],
    };
    let blocks: &[(&str, &str)] = match language {
        "Python" => &[("\"\"\"", "\"\"\""), ("'''", "'''")],
        "Ruby" | "Shell" | "SQL" => &[],
        "HTML" | "Vue" | "Svelte" => &[("<!--", "-->")],
        _ => &[("/*", "*/")],
    };
    let mut rest = text.trim_start_matches('\u{feff}');
    // A few comments can be for tools before the first one that is for people.
    for _ in 0..12 {
        rest = rest.trim_start();
        let line = rest.lines().next()?.trim_end();
        if line.starts_with("#!") || matches!(line.trim_end_matches(';'), "'use client'" | "\"use client\"" | "'use strict'" | "\"use strict\"") || line.starts_with("# -*-") {
            rest = &rest[line.len()..];
            continue;
        }
        let words = if let Some((open, close)) = blocks.iter().find(|(open, _)| rest.starts_with(open)) {
            let (inside, after) = rest[open.len()..].split_once(close)?;
            rest = after;
            // The first paragraph is enough.
            let lines = inside.lines().map(|line| line.trim().trim_start_matches(['*', '!']).trim());
            let lines = lines.map(|line| ["@fileoverview", "@file", "@module"].iter().find_map(|word| line.strip_prefix(word)).unwrap_or(line).trim());
            lines.skip_while(|line| line.is_empty()).take_while(|line| !line.is_empty() && !line.starts_with('@')).collect::<Vec<_>>().join(" ")
        } else {
            let mark = line_marks.iter().find(|mark| line.starts_with(**mark))?;
            let mut lines = Vec::new();
            while let Some(line) = rest.lines().next().filter(|line| line.trim_start().starts_with(*mark)) {
                lines.push(line.trim_start().trim_start_matches(*mark).trim());
                rest = &rest[line.len()..];
                rest = rest.strip_prefix('\r').unwrap_or(rest);
                rest = rest.strip_prefix('\n').unwrap_or(rest);
            }
            lines.into_iter().skip_while(|line| line.is_empty()).take_while(|line| !line.is_empty()).collect::<Vec<_>>().join(" ")
        };
        if let Some(words) = sentence(&words).filter(|_| !is_noise(&words)) {
            return Some(words);
        }
    }
    None
}

/// What a file has inside for others: `Button, IconButton and 3 more`.
pub fn names(text: &str, language: &str) -> Option<String> {
    let mut found: Vec<&str> = Vec::new();
    let starts: &[&str] = match language {
        "TypeScript" | "JavaScript" | "Vue" | "Svelte" => &[
            "export default async function ",
            "export default function ",
            "export default class ",
            "export async function ",
            "export function ",
            "export abstract class ",
            "export class ",
            "export const ",
            "export let ",
            "export enum ",
            "export interface ",
            "export type ",
            "export default ",
        ],
        "Rust" => &["pub fn ", "pub async fn ", "pub struct ", "pub enum ", "pub trait "],
        "Python" => &["class ", "def ", "async def "],
        "Go" => &["func ", "type "],
        "Swift" | "Kotlin" | "Java" | "C#" | "Dart" | "PHP" => &[
            "public class ",
            "public struct ",
            "public final class ",
            "final class ",
            "data class ",
            "class ",
            "struct ",
            "protocol ",
            "interface ",
            "enum ",
            "object ",
            "fun ",
            "func ",
        ],
        "Ruby" => &["class ", "module ", "def "],
        _ => &[],
    };
    for line in text.lines() {
        let Some(rest) = starts.iter().find_map(|start| line.strip_prefix(start)) else { continue };
        let name = rest.split(|ch: char| !ch.is_alphanumeric() && ch != '_' && ch != '$').next().unwrap_or_default();
        if !name.is_empty() && !name.starts_with('_') && !matches!(name, "function" | "class" | "async" | "new") && !found.contains(&name) {
            found.push(name);
        }
    }
    let more = found.len().saturating_sub(NAMES);
    match found[..] {
        [] => None,
        [one] => Some(one.into()),
        _ if more > 0 => Some(format!("{} and {more} more", found[..NAMES].join(", "))),
        [ref first @ .., last] => Some(format!("{} and {last}", first.join(", "))),
    }
}

/// The first real sentence of a README.
pub fn readme(text: &str) -> Option<String> {
    let mut is_code = false;
    let mut words = String::new();
    for line in text.lines().take(200).map(str::trim) {
        if line.starts_with("```") {
            is_code = !is_code;
            continue;
        }
        let is_prose = !is_code && line.starts_with(|ch: char| ch.is_alphanumeric() || matches!(ch, '*' | '_' | '`' | '>' | '"')) && !line.starts_with("* ");
        if is_prose {
            words = words + line + " ";
        } else if !words.is_empty() {
            break;
        }
    }
    // `[words](address)` is only its words.
    let mut plain = String::new();
    let mut rest = words.trim_start_matches(['>', ' ']);
    while let Some((before, after)) = rest.split_once('[') {
        plain += before;
        match after.split_once("](").and_then(|(name, after)| Some((name, after.split_once(')')?.1))) {
            Some((name, after)) => (plain, rest) = (plain + name, after),
            None => (plain, rest) = (plain + "[", after),
        }
    }
    sentence(&(plain + rest).replace("**", "").replace(['`', '_'], ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_words_for_people() {
        let said = |text: &str, language: &str| comment(text, language).unwrap_or_default();
        assert_eq!(said("//! The right side. In a wide\n//! window.\nuse x;", "Rust"), "The right side");
        assert_eq!(said("/* eslint-disable */\n'use client'\n/**\n * Shows all rooms\n * of a project.\n *\n * @param x\n */", "TypeScript"), "Shows all rooms of a project");
        assert_eq!(said("#!/usr/bin/env python\n\"\"\"Reads the mail and sorts it.\n\nMore.\"\"\"", "Python"), "Reads the mail and sorts it");
        assert_eq!(said("// Copyright 2026 Somebody, all rights\n\n// Counts every visit once\nconst x = 1", "JavaScript"), "Counts every visit once");
        // No words for people: code that is switched off, a single name, or nothing at all.
        for text in ["// const x = 1;\nx", "// Button\nx", "import x from 'y'\n// Later words do not count here", "", "/* never closed", "\u{feff}"] {
            assert_eq!(comment(text, "TypeScript"), None, "{text}");
        }
    }

    #[test]
    fn names_what_is_inside() {
        let text = "export default function Header() {}\nexport const SIZE = 1\nconst own = 2\nexport type Props = {}\nexport interface Other {}\n";
        assert_eq!(names(text, "TypeScript").unwrap(), "Header, SIZE, Props and 1 more");
        assert_eq!((names("pub fn a() {}\npub struct B;", "Rust").unwrap(), names("def a(): pass", "Python").unwrap()), ("a and B".into(), "a".into()));
        assert_eq!(names("x = 1", "Python"), None);
    }

    #[test]
    fn reads_a_readme() {
        let text = "# Shop\n\n[![build](x)](y)\n<img src=x>\n\n```\nnpm i\n```\n\n**Shop** sells [plants](https://x.y) to\neverybody. It is small.\n";
        assert_eq!(readme(text).unwrap(), "Shop sells plants to everybody");
        assert_eq!((readme("# Only a title\n"), readme("a [b c d")), (None, Some("a [b c d".into())));
    }

    #[test]
    fn knows_common_folders() {
        assert_eq!((folder("src/Components"), folder("src/zebra")), (Some("building blocks of the screens"), None));
        assert_eq!(FOLDERS[BESIDE].0[0], "examples");
        assert!(is_beside("a/tests/x.ts") && is_beside("src/a.test.ts") && !is_beside("src/a.ts") && !is_beside("src/animations"));
    }
}
