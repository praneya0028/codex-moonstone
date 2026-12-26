//! Reads a project for the map: its files, which of them need which, and the tables of its database. It only reads, all of it happens on
//! your computer, and no model is asked.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MOST_FILES: usize = 6000;
const LARGEST: u64 = 400_000;
/// Reading ends here. What is not read by then is on the map without its lines.
const LONGEST: Duration = Duration::from_secs(6);
const GROUPS: usize = 18;
const MOST_GROUPS: usize = 26;
pub const DATABASE: &str = "database";
/// Folders with only a few files share one group.
pub const REST: &str = "everything else";
/// In a project as small as this every file has a place of its own.
const SMALL: usize = 60;

const LANGUAGES: [(&str, &[&str]); 20] = [
    ("TypeScript", &["ts", "tsx", "mts", "cts"]),
    ("JavaScript", &["js", "jsx", "mjs", "cjs"]),
    ("Python", &["py"]),
    ("Rust", &["rs"]),
    ("Go", &["go"]),
    ("Swift", &["swift"]),
    ("Kotlin", &["kt", "kts"]),
    ("Java", &["java"]),
    ("C", &["c", "h"]),
    ("C++", &["cc", "cpp", "cxx", "hpp", "hh", "mm"]),
    ("C#", &["cs"]),
    ("Ruby", &["rb"]),
    ("PHP", &["php"]),
    ("Dart", &["dart"]),
    ("Vue", &["vue"]),
    ("Svelte", &["svelte"]),
    ("SQL", &["sql", "prisma"]),
    ("CSS", &["css", "scss", "sass", "less"]),
    ("HTML", &["html"]),
    ("Shell", &["sh", "bash", "zsh"]),
];
/// Folders with code that somebody else wrote or a program made.
const FOREIGN: [&str; 14] =
    ["node_modules", "dist", "build", "target", "vendor", "Pods", "__pycache__", "coverage", "venv", "site-packages", "DerivedData", "bower_components", "out", "generated"];

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The path from the top of the project, or the name of a table.
    pub name: String,
    pub group: usize,
    /// How many others need it.
    pub used: u32,
    pub is_table: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub name: String,
    /// The most needed first.
    pub nodes: Vec<usize>,
    /// Other groups with how many threads lead there, the thickest first.
    pub uses: Vec<(usize, u32)>,
    pub used_by: Vec<(usize, u32)>,
}

#[derive(Debug, Default)]
pub struct Atlas {
    pub name: String,
    pub nodes: Vec<Node>,
    pub groups: Vec<Group>,
    /// Who needs whom.
    pub links: Vec<(usize, usize)>,
    /// Lines of code by language, the most first.
    pub languages: Vec<(&'static str, usize)>,
    pub lines: usize,
    pub files: usize,
    pub tables: usize,
    /// Every group is one file.
    pub is_small: bool,
}

fn language(path: &str) -> Option<&'static str> {
    let ending = path.rsplit('/').next()?.rsplit_once('.')?.1;
    LANGUAGES.iter().find(|(_, endings)| endings.contains(&ending)).map(|(name, _)| *name)
}

fn is_own(path: &str) -> bool {
    !path.split('/').any(|part| FOREIGN.contains(&part) || (part.starts_with('.') && part.len() > 1)) && !path.contains(".min.") && !path.ends_with(".d.ts")
}

/// All files of the project from its top, without those that git ignores.
fn list(folder: &Path) -> Result<(PathBuf, Vec<String>), &'static str> {
    let git = |folder: &Path, args: &[&str]| {
        let out = Command::new("git").arg("-C").arg(folder).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        out.status.success().then_some(out.stdout)
    };
    if let Some(top) = git(folder, &["rev-parse", "--show-toplevel"]) {
        let top = PathBuf::from(String::from_utf8_lossy(&top).trim_end_matches('\n').to_string());
        let files = git(&top, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).ok_or("git cannot list the files here")?;
        let mut files: Vec<String> = files.split(|byte| *byte == 0).filter(|name| !name.is_empty()).map(|name| String::from_utf8_lossy(name).into_owned()).collect();
        files.sort_unstable();
        files.dedup();
        return Ok((top, files));
    }
    // Without git only a real project folder is read, never your whole home.
    if folder.parent().is_none() || std::env::var_os("HOME").is_some_and(|home| Path::new(&home) == folder) {
        return Err("Open Codex in the folder of a project");
    }
    let (mut files, mut folders) = (Vec::new(), vec![folder.to_path_buf()]);
    while let Some(here) = folders.pop() {
        for entry in fs::read_dir(&here).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            let Ok(path) = entry.path().strip_prefix(folder).map(|path| path.to_string_lossy().into_owned()) else { continue };
            if kind.is_dir() && is_own(&path) {
                folders.push(entry.path());
            } else if kind.is_file() {
                files.push(path);
            }
        }
        if files.len() > MOST_FILES * 4 {
            break;
        }
    }
    files.sort_unstable();
    Ok((folder.to_path_buf(), files))
}

pub fn read(folder: &Path) -> Result<Atlas, &'static str> {
    let (top, all) = list(folder)?;
    // A name with something else than letters in it could press keys later.
    let all: Vec<String> = all.into_iter().filter(|path| !path.contains(char::is_control)).collect();
    let packages = packages(&top, &all);
    let mut files: Vec<String> = all.into_iter().filter(|path| is_own(path) && language(path).is_some()).collect();
    if files.is_empty() {
        return Err("There is no code in this folder yet");
    }
    files.truncate(MOST_FILES);
    let started = Instant::now();
    let index = Index::new(&files, packages);
    let mut atlas =
        Atlas { name: top.file_name().unwrap_or_default().to_string_lossy().replace(char::is_control, ""), files: files.len(), is_small: files.len() <= SMALL, ..Atlas::default() };
    let mut lines: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut tables: Vec<(String, usize, Vec<String>)> = Vec::new();
    for (i, path) in files.iter().enumerate() {
        let file = top.join(path);

        if !is_plain(&file) || started.elapsed() > LONGEST {
            continue;
        }
        let Ok(bytes) = fs::read(&file) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let language = language(path).unwrap_or_default();
        *lines.entry(language).or_default() += text.lines().count();
        let mut wanted: Vec<usize> = needs(&text, language).iter().filter_map(|need| index.find(i, need, language)).filter(|other| *other != i).collect();
        wanted.sort_unstable();
        wanted.dedup();
        atlas.links.extend(wanted.into_iter().map(|other| (i, other)));
        for (name, others) in tables_in(&text, language) {
            if !tables.iter().any(|table| table.0 == name) {
                tables.push((name, i, others));
            }
        }
    }
    let (names, group_of) = if files.len() <= SMALL { (files.clone(), (0..files.len()).collect()) } else { groups(&files) };
    atlas.nodes = files.iter().zip(&group_of).map(|(path, group)| Node { name: path.clone(), group: *group, used: 0, is_table: false }).collect();
    atlas.groups = names.into_iter().map(|name| Group { name, ..Group::default() }).collect();
    if !tables.is_empty() {
        atlas.tables = tables.len();
        let (first, group) = (atlas.nodes.len(), atlas.groups.len());
        atlas.groups.push(Group { name: DATABASE.into(), ..Group::default() });
        atlas.nodes.extend(tables.iter().map(|table| Node { name: table.0.clone(), group, used: 0, is_table: true }));
        for (i, (_, file, others)) in tables.iter().enumerate() {
            atlas.links.push((*file, first + i));
            let others = others.iter().filter_map(|other| tables.iter().position(|table| table.0 == *other)).filter(|other| *other != i);
            atlas.links.extend(others.map(|other| (first + i, first + other)));
        }
    }
    atlas.count();
    atlas.languages = lines.into_iter().filter(|(_, count)| *count > 0).collect();
    atlas.languages.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    atlas.lines = atlas.languages.iter().map(|(_, count)| count).sum();
    Ok(atlas)
}

impl Atlas {
    fn count(&mut self) {
        for &(_, to) in &self.links {
            self.nodes[to].used += 1;
        }
        let mut between: HashMap<(usize, usize), u32> = HashMap::new();
        for &(from, to) in &self.links {
            let pair = (self.nodes[from].group, self.nodes[to].group);
            if pair.0 != pair.1 {
                *between.entry(pair).or_default() += 1;
            }
        }
        for (i, node) in self.nodes.iter().enumerate() {
            self.groups[node.group].nodes.push(i);
        }
        for ((from, to), count) in between {
            self.groups[from].uses.push((to, count));
            self.groups[to].used_by.push((from, count));
        }
        for group in &mut self.groups {
            group.nodes.sort_by_key(|&i| (std::cmp::Reverse(self.nodes[i].used), i));
            group.uses.sort_by_key(|&(other, count)| (std::cmp::Reverse(count), other));
            group.used_by.sort_by_key(|&(other, count)| (std::cmp::Reverse(count), other));
        }
    }
}

/// Folders that are worth a place of their own: the largest one is opened until there are enough.
fn groups(files: &[String]) -> (Vec<String>, Vec<usize>) {
    let mut found: BTreeMap<String, Vec<usize>> = BTreeMap::from([(String::new(), (0..files.len()).collect())]);
    let mut done: Vec<String> = Vec::new();
    // One that holds a large part of the project is opened even then. The smallest ones share a place in the end.
    while found.len() < GROUPS * 4 {
        let enough = if found.len() < GROUPS { (files.len() / 16).max(5) } else { files.len() / 7 };
        let Some(name) = found.iter().filter(|(name, inside)| inside.len() > enough && !done.contains(name)).max_by_key(|(_, inside)| inside.len()).map(|(name, _)| name.clone())
        else {
            break;
        };
        let inside = found.remove(&name).unwrap_or_default();
        let start = if name.is_empty() { 0 } else { name.len() + 1 };
        for i in inside {
            // A file directly in the folder stays with the folder.
            let below = files[i][start..].split_once('/').map(|(part, _)| if name.is_empty() { part.to_string() } else { format!("{name}/{part}") });
            found.entry(below.unwrap_or_else(|| name.clone())).or_default().push(i);
        }
        done.push(name);
    }
    let mut parts: Vec<(String, Vec<usize>)> = found.into_iter().collect();
    parts.sort_by_key(|(_, inside)| std::cmp::Reverse(inside.len()));
    if parts.len() > MOST_GROUPS {
        let rest: Vec<usize> = parts.split_off(MOST_GROUPS - 1).into_iter().flat_map(|part| part.1).collect();
        parts.push((REST.into(), rest));
    }
    let mut group_of = vec![0; files.len()];
    for (i, (_, inside)) in parts.iter().enumerate() {
        inside.iter().for_each(|&file| group_of[file] = i);
    }
    (parts.into_iter().map(|(name, _)| if name.is_empty() { "top level".into() } else { name }).collect(), group_of)
}

/// Pipes, links to somewhere else and very large files are not opened.
fn is_plain(file: &Path) -> bool {
    fs::symlink_metadata(file).is_ok_and(|about| about.is_file() && about.len() <= LARGEST)
}

/// Packages of this project by the name others use for them, and the folder of each.
fn packages(top: &Path, all: &[String]) -> Vec<(String, String)> {
    let folder = |path: &str| path.rsplit_once('/').map_or(String::new(), |(folder, _)| folder.to_string());
    let mut found = Vec::new();
    for path in all.iter().filter(|path| is_own(path)).filter(|path| path.ends_with("package.json") || path.ends_with("go.mod")).take(300) {
        let file = top.join(path);
        let Some(text) = is_plain(&file).then(|| fs::read_to_string(file).ok()).flatten() else { continue };
        let name = if path.ends_with("go.mod") {
            text.lines().find_map(|line| line.strip_prefix("module ")).map(|name| name.trim().to_string())
        } else {
            serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|about| about["name"].as_str().map(String::from))
        };
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            found.push((name, folder(path)));
        }
    }
    found.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    found
}

struct Index<'a> {
    files: &'a [String],
    /// By path without its ending, and by folder for the file that speaks for it.
    exact: HashMap<String, usize>,
    /// By the last part of the path.
    last: HashMap<&'a str, Vec<usize>>,
    /// The first file of every folder.
    folders: HashMap<&'a str, usize>,
    packages: Vec<(String, String)>,
}

fn stem(path: &str) -> &str {
    let name = path.rfind('/').map_or(0, |at| at + 1);
    path[name..].find('.').filter(|at| *at > 0).map_or(path, |at| &path[..name + at])
}

/// `a/b/../c` is `a/c`.
fn walk(folder: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()?),
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

impl<'a> Index<'a> {
    fn new(files: &'a [String], packages: Vec<(String, String)>) -> Index<'a> {
        let (mut exact, mut last, mut folders) = (HashMap::new(), HashMap::<&str, Vec<usize>>::new(), HashMap::new());
        for (i, path) in files.iter().enumerate() {
            let short = stem(path);
            exact.entry(path.clone()).or_insert(i);
            exact.entry(short.to_string()).or_insert(i);
            let (folder, name) = short.rsplit_once('/').unwrap_or(("", short));
            if matches!(name, "index" | "mod" | "__init__" | "lib" | "main") && (name != "main" || !exact.contains_key(folder)) {
                exact.entry(folder.to_string()).or_insert(i);
            }
            last.entry(name).or_default().push(i);
            folders.entry(folder).or_insert(i);
        }
        Index { files, exact, last, folders, packages }
    }

    fn at(&self, path: &str) -> Option<usize> {
        self.exact.get(path).or_else(|| self.exact.get(stem(path))).copied()
    }

    /// The file whose path ends like this, the one closest to `from`.
    fn ending(&self, from: usize, path: &str) -> Option<usize> {
        let path = stem(path.trim_matches('/'));
        let name = path.rsplit('/').next()?;
        let near = |i: usize| self.files[i].bytes().zip(self.files[from].bytes()).take_while(|(a, b)| a == b).count();
        let fits = |i: &&usize| {
            let short = stem(&self.files[**i]);
            short == path || short.strip_suffix(path).is_some_and(|before| before.ends_with('/'))
        };
        let direct = self.last.get(name).into_iter().flatten().filter(fits).max_by_key(|i| near(**i)).copied();
        // Or a folder with a file that speaks for it.
        direct.or_else(|| {
            ["index", "mod", "__init__"].iter().find_map(|speaker| {
                let whole = format!("{path}/{speaker}");
                self.last.get(speaker).into_iter().flatten().filter(|i| stem(&self.files[**i]).ends_with(&whole)).max_by_key(|i| near(**i)).copied()
            })
        })
    }

    fn find(&self, from: usize, need: &str, language: &str) -> Option<usize> {
        let folder = self.files[from].rsplit_once('/').map_or("", |(folder, _)| folder);
        match language {
            "Rust" => {
                let mut parts: Vec<&str> = need.split("::").collect();
                let start = match parts[0] {
                    // Its own module, next to it or in its folder.
                    "mod" => {
                        let name = parts.get(1)?;
                        let own = stem(&self.files[from]);
                        return self.at(&walk(folder, name)?).filter(|at| *at != from).or_else(|| self.at(&format!("{own}/{name}")));
                    }
                    "crate" => folder.rfind("src").map(|at| &folder[..at + 3]).unwrap_or(folder).to_string(),
                    "super" => folder.to_string(),
                    _ => return None,
                };
                parts.remove(0);
                // The last parts can be names inside a file.
                while !parts.is_empty() {
                    let path = walk(&start, &parts.join("/"))?;
                    if let Some(&found) = self.exact.get(&path).or_else(|| self.exact.get(&format!("{path}/mod"))) {
                        return Some(found);
                    }
                    parts.pop();
                }
                None
            }
            "Python" => {
                let dots = need.bytes().take_while(|byte| *byte == b'.').count();
                let path = need[dots..].replace('.', "/");
                if dots > 0 {
                    let up = "../".repeat(dots - 1);
                    let whole = walk(folder, &format!("{up}{path}"))?;
                    return self.exact.get(&whole).copied().or_else(|| self.exact.get(whole.rsplit_once('/')?.0).copied());
                }
                self.ending(from, &path).or_else(|| self.ending(from, path.rsplit_once('/')?.0))
            }
            "Go" => {
                let (name, folder) = self.packages.iter().find(|(name, _)| need.starts_with(name.as_str()))?;
                self.folders.get(walk(folder, &need[name.len()..])?.as_str()).copied()
            }
            "Java" | "Kotlin" | "C#" => self.ending(from, &need.replace('.', "/")),
            "C" | "C++" => self.at(&walk(folder, need)?).or_else(|| self.ending(from, need)),
            _ if need.starts_with('.') => self.at(&walk(folder, need)?),
            "CSS" | "Ruby" | "Dart" | "PHP" => self.ending(from, need),
            _ => {
                for sign in ["@/", "~/", "#/", "$lib/"] {
                    if let Some(rest) = need.strip_prefix(sign) {
                        return self.ending(from, rest);
                    }
                }
                if let Some((name, folder)) = self.packages.iter().find(|(name, _)| need == name || need.strip_prefix(name.as_str()).is_some_and(|rest| rest.starts_with('/'))) {
                    let rest = &need[name.len()..];
                    let mut places = [format!("{folder}/src{rest}"), format!("{folder}{rest}"), format!("{folder}/src/index")].into_iter();
                    return places.find_map(|place| self.at(place.trim_start_matches('/')));
                }
                // Many projects count from `src`.
                need.contains('/').then(|| self.exact.get(&format!("src/{need}")).copied()).flatten()
            }
        }
    }
}

/// What a file says it needs, as it is written there.
fn needs(text: &str, language: &str) -> Vec<String> {
    let mut found = Vec::new();
    match language {
        "Rust" => {
            for line in text.lines().map(str::trim_start) {
                let line = ["pub(crate) ", "pub(super) ", "pub "].iter().find_map(|word| line.strip_prefix(word)).unwrap_or(line);
                if let Some(name) = line.strip_prefix("mod ").and_then(|rest| rest.strip_suffix(';')) {
                    found.push(format!("mod::{}", name.trim()));
                } else if let Some(path) = line.strip_prefix("use ") {
                    let (head, names) = path.split_once('{').unwrap_or((path, ""));
                    let head = head.trim_end_matches([';', ' ', ':']).split(" as ").next().unwrap_or_default().trim_end_matches("::*");
                    if head == "crate" || head == "super" {
                        found.extend(
                            names
                                .split([',', '}', '{'])
                                .filter(|name| !matches!(name.trim(), "" | ";" | "self"))
                                .map(|name| format!("{head}::{}", name.trim().trim_end_matches(';').split(" as ").next().unwrap_or_default())),
                        );
                    } else {
                        found.push(head.into());
                    }
                }
            }
        }
        "Python" => {
            for line in text.lines().map(str::trim_start) {
                if let Some((path, names)) = line.strip_prefix("from ").and_then(|rest| rest.split_once(" import ")) {
                    let path = path.trim();
                    // A name can be a module of its own.
                    for name in names.trim_matches(['(', ')', ' ']).split(',').take(12) {
                        let name = name.trim().split(' ').next().unwrap_or_default().trim_matches(['(', ')']);
                        found.push(if path.ends_with('.') { format!("{path}{name}") } else { format!("{path}.{name}") });
                    }
                } else if let Some(paths) = line.strip_prefix("import ") {
                    found.extend(paths.split(',').map(|path| path.trim().split(' ').next().unwrap_or_default().to_string()));
                }
            }
        }
        "Go" => {
            let mut is_inside = false;
            for line in text.lines().map(str::trim) {
                match line {
                    "import (" => is_inside = true,
                    ")" => is_inside = false,
                    line if is_inside || line.starts_with("import ") => found.extend(line.split('"').nth(1).map(String::from)),
                    _ => {}
                }
            }
        }
        "Java" | "Kotlin" => found
            .extend(text.lines().filter_map(|line| line.trim().strip_prefix("import ")).map(|path| path.trim_start_matches("static ").trim_end_matches([';', ' ']).to_string())),
        "C#" => {}
        "C" | "C++" => found.extend(text.lines().filter_map(|line| line.trim_start().strip_prefix("#include")).filter_map(|rest| rest.split('"').nth(1).map(String::from))),
        "Ruby" => {
            for line in text.lines().map(str::trim_start).filter(|line| line.starts_with("require")) {
                found.extend(line.split(['"', '\'']).nth(1).map(String::from));
            }
        }
        "SQL" | "HTML" | "Shell" | "Swift" => {}
        "CSS" => {
            for word in ["@import", "@use", "@forward"] {
                found.extend(text.split(word).skip(1).filter_map(|rest| rest.split(['"', '\'']).nth(1)).filter(|path| path.len() < 200).map(String::from));
            }
        }
        // Everything with the words of JavaScript.
        _ => {
            for word in ["from", "import", "require(", "import("] {
                for (at, _) in text.match_indices(word) {
                    let rest = text[at + word.len()..].trim_start();
                    let Some(quote) = rest.chars().next().filter(|ch| matches!(ch, '"' | '\'' | '`')) else { continue };
                    if let Some((path, _)) = rest[1..].split_once(quote).filter(|(path, _)| !path.is_empty() && path.len() < 200 && !path.contains(['\n', '$'])) {
                        found.push(path.into());
                    }
                }
            }
        }
    }
    found.retain(|need| !need.is_empty());
    found
}

/// Tables that a file sets up, each with the ones it points to.
fn tables_in(text: &str, language: &str) -> Vec<(String, Vec<String>)> {
    let clean = |name: &str| name.trim_matches(['"', '\'', '`', '[', ']', '(', ';', ',']).rsplit('.').next().unwrap_or_default().trim_matches(['"', '`']).to_string();
    let is_name = |name: &String| !name.is_empty() && name.len() < 64 && name.chars().all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '-');
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    match language {
        "SQL" => {
            let upper = text.to_ascii_uppercase();
            for (at, _) in upper.match_indices("CREATE TABLE") {
                let rest = &text[at + 12..];
                let mut words = rest.split_whitespace().peekable();
                while words.peek().is_some_and(|word| ["IF", "NOT", "EXISTS"].contains(&word.to_ascii_uppercase().as_str())) {
                    words.next();
                }
                let name = clean(words.next().unwrap_or_default().split('(').next().unwrap_or_default());
                let body = &rest[..rest.find(';').unwrap_or(rest.len())];
                let others = body
                    .to_ascii_uppercase()
                    .match_indices("REFERENCES")
                    .map(|(at, _)| clean(body[at + 10..].trim_start().split(['(', ' ', '\n', ',']).next().unwrap_or_default()))
                    .collect();
                found.push((name, others));
            }
            let mut model: Option<(String, Vec<String>)> = None;
            for line in text.lines().map(str::trim) {
                if let Some(name) = line.strip_prefix("model ").and_then(|rest| rest.strip_suffix('{')) {
                    model = Some((name.trim().into(), Vec::new()));
                } else if line == "}" {
                    found.extend(model.take());
                } else if let (Some((_, others)), true) = (&mut model, line.contains("@relation(")) {
                    others.extend(line.split_whitespace().nth(1).map(|kind| kind.trim_end_matches(['?', '[', ']']).to_string()));
                }
            }
        }
        "TypeScript" | "JavaScript" => {
            for word in ["sqliteTable(", "pgTable(", "mysqlTable("] {
                found.extend(
                    text.split(word)
                        .skip(1)
                        .filter_map(|rest| rest.trim_start().strip_prefix(['"', '\'', '`']))
                        .filter_map(|rest| rest.split(['"', '\'', '`']).next())
                        .map(|name| (name.to_string(), Vec::new())),
                );
            }
        }
        "Python" => {
            for line in text.lines().map(str::trim) {
                if let Some(name) = line.strip_prefix("__tablename__").and_then(|rest| rest.split(['"', '\'']).nth(1)) {
                    found.push((name.into(), Vec::new()));
                } else if let Some((name, _)) = line.strip_prefix("class ").and_then(|rest| rest.split_once("(models.Model)")) {
                    found.push((name.into(), Vec::new()));
                }
            }
        }
        "Ruby" => found.extend(
            text.lines().filter_map(|line| line.trim().strip_prefix("create_table")).filter_map(|rest| rest.split(['"', '\'']).nth(1)).map(|name| (name.to_string(), Vec::new())),
        ),
        _ => {}
    }
    found.retain(|(name, _)| is_name(name));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> Atlas {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let top = std::env::temp_dir().join(format!("moonstone-atlas-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        for (path, text) in files {
            fs::create_dir_all(top.join(path).parent().unwrap()).unwrap();
            fs::write(top.join(path), text).unwrap();
        }
        let atlas = read(&top);
        fs::remove_dir_all(&top).unwrap();
        atlas.unwrap()
    }

    fn links(atlas: &Atlas) -> Vec<(&str, &str)> {
        let mut links: Vec<(&str, &str)> = atlas.links.iter().map(|&(from, to)| (atlas.nodes[from].name.as_str(), atlas.nodes[to].name.as_str())).collect();
        links.sort_unstable();
        links
    }

    #[test]
    fn follows_javascript() {
        let atlas = project(&[
            ("package.json", r#"{"name":"shop"}"#),
            ("packages/ui/package.json", r#"{"name":"@shop/ui"}"#),
            ("packages/ui/src/index.ts", "export * from './button'"),
            ("packages/ui/src/button.tsx", "import React from 'react'"),
            ("src/app.tsx", "import { Button } from '@shop/ui'\nimport { cart } from \"~/cart\"\nconst x = import('./pages/home')\n// from here on"),
            ("src/cart/index.ts", "const a = require('../lib/math.js')"),
            ("src/lib/math.ts", ""),
            ("src/pages/home.tsx", "import type {A} from '../app'"),
            ("node_modules/react/index.js", "import './x'"),
        ]);
        assert_eq!(
            links(&atlas),
            [
                ("packages/ui/src/index.ts", "packages/ui/src/button.tsx"),
                ("src/app.tsx", "packages/ui/src/index.ts"),
                ("src/app.tsx", "src/cart/index.ts"),
                ("src/app.tsx", "src/pages/home.tsx"),
                ("src/cart/index.ts", "src/lib/math.ts"),
                ("src/pages/home.tsx", "src/app.tsx"),
            ]
        );
        assert_eq!((atlas.files, atlas.languages[0].0), (6, "TypeScript"));
    }

    #[test]
    fn follows_other_languages() {
        let atlas = project(&[
            ("src/main.rs", "mod app;\nmod ui;\nuse crate::ui::button::Button;\nuse std::fs;"),
            ("src/app.rs", "use crate::{ui, missing};\nuse super::ui::button;"),
            ("src/ui/mod.rs", "pub mod button;"),
            ("src/ui/button.rs", ""),
            ("py/shop/__init__.py", ""),
            ("py/shop/models.py", "import os"),
            ("py/shop/views.py", "from .models import Item\nfrom shop import models\nfrom . import tools"),
            ("py/shop/tools.py", ""),
            ("go/go.mod", "module example.com/shop\n"),
            ("go/main.go", "import (\n\t\"fmt\"\n\t\"example.com/shop/cart\"\n)"),
            ("go/cart/cart.go", ""),
            ("c/a.c", "#include \"a.h\"\n#include <stdio.h>"),
            ("c/a.h", ""),
        ]);
        let links = links(&atlas);
        for wanted in [
            ("src/main.rs", "src/app.rs"),
            ("src/main.rs", "src/ui/mod.rs"),
            ("src/main.rs", "src/ui/button.rs"),
            ("src/app.rs", "src/ui/mod.rs"),
            ("src/app.rs", "src/ui/button.rs"),
            ("src/ui/mod.rs", "src/ui/button.rs"),
            ("py/shop/views.py", "py/shop/models.py"),
            ("py/shop/views.py", "py/shop/tools.py"),
            ("go/main.go", "go/cart/cart.go"),
        ] {
            assert!(links.contains(&wanted), "{wanted:?} {links:?}");
        }
    }

    #[test]
    fn finds_the_tables() {
        let atlas = project(&[
            ("db/001.sql", "CREATE TABLE users (id int);\ncreate table if not exists \"public\".\"orders\" (id int, user_id int REFERENCES users(id));"),
            ("db/schema.ts", "export const items = sqliteTable('items', {})\nexport const a = pgTable(\n  \"carts\", {})"),
            ("prisma/schema.prisma", "model Post {\n  id Int\n  author Author @relation(fields: [x])\n}\nmodel Author {\n  id Int\n}"),
            ("app/models.py", "class Shop(models.Model):\n  pass\nclass Bill(Base):\n  __tablename__ = 'bills'"),
        ]);
        let mut tables: Vec<&str> = atlas.nodes.iter().filter(|node| node.is_table).map(|node| node.name.as_str()).collect();
        tables.sort_unstable();
        assert_eq!(tables, ["Author", "Post", "Shop", "bills", "carts", "items", "orders", "users"]);
        assert!(links(&atlas).contains(&("orders", "users")) && links(&atlas).contains(&("Post", "Author")));
        assert_eq!(atlas.groups.last().unwrap().name, DATABASE);
    }

    #[test]
    fn a_name_cannot_press_keys() {
        let atlas = project(&[("a.ts", ""), ("x\u{1b}[201~\rtext.ts", "")]);
        assert_eq!(atlas.nodes.iter().map(|node| node.name.as_str()).collect::<Vec<_>>(), ["a.ts"]);
    }

    #[test]
    fn makes_groups_of_a_good_size() {
        let files: Vec<String> = (0..900).map(|i| format!("src/{}/{}/file{i}.ts", ["app", "lib", "ui", "api"][i % 4], i % 9)).chain(["main.ts".into()]).collect();
        let (names, group_of) = groups(&files);
        assert!((8..=MOST_GROUPS).contains(&names.len()), "{names:?}");
        assert!(group_of.iter().all(|group| *group < names.len()) && names.iter().any(|name| name == "top level" || name == "everything else"));
        assert_eq!(groups(&["a.rs".into()]).0, ["top level"]);
    }

    #[test]
    fn stays_out_of_your_home() {
        assert!(read(Path::new("/")).is_err());
    }
}
