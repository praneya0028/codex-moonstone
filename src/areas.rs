//! Splits a project into the few areas that you can take in at a glance, and puts them in order: whoever uses others stands above, and
//! what the others build on stands below.

use std::collections::{BTreeMap, HashMap};

use crate::about;
use crate::atlas::Atlas;

/// Boxes at most, and how many are enough to stop opening folders.
const MOST: usize = 14;
const ENOUGH: usize = 8;
const FEW: usize = 6;
const ROWS: usize = 5;
pub const DATABASE: &str = "database";
const REST: &str = "everything else";

#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub title: String,
    /// The folder or the file, from the top of the project.
    pub path: String,
    pub about: String,
    /// The most needed first.
    pub files: Vec<usize>,
    /// Other areas with how many files need something there, the strongest first.
    pub uses: Vec<(usize, u32)>,
    pub used_by: Vec<(usize, u32)>,
    pub row: usize,
    /// Tests, scripts and whatever has nothing to do with the rest.
    pub is_beside: bool,
    /// It is this one file.
    pub is_file: bool,
    /// A folder that you can look into.
    pub is_folder: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Folder,
    /// The files directly in a folder whose other folders stand on their own.
    Own,
    File,
    Rest,
}

struct Part {
    path: String,
    files: Vec<usize>,
    kind: Kind,
}

fn below<'a>(path: &'a str, folder: &str) -> &'a str {
    if folder.is_empty() { path } else { path.get(folder.len() + 1..).unwrap_or(path) }
}

fn split(atlas: &Atlas, inside: &str) -> Vec<Part> {
    let name = |file: usize| atlas.nodes[file].name.as_str();
    let is_in = |path: &str| inside.is_empty() || path.strip_prefix(inside).is_some_and(|rest| rest.starts_with('/'));
    let all: Vec<usize> = (0..atlas.nodes.len()).filter(|&file| !atlas.nodes[file].is_table && is_in(name(file))).collect();
    let single = |file: usize| Part { path: name(file).into(), files: vec![file], kind: Kind::File };
    if all.len() <= MOST {
        return all.into_iter().map(single).collect();
    }
    let total = all.len();
    let has_folders = |part: &Part| part.kind == Kind::Folder && part.files.iter().any(|&file| below(name(file), &part.path).contains('/'));
    let mut parts = vec![Part { path: inside.into(), files: all, kind: Kind::Folder }];
    // The largest folder is opened until there are enough of them. One that is most of the project says too little, so it is opened even
    // then, and the smallest ones share a box in the end.
    while parts.len() < MOST * 4 {
        let size = |part: &Part| part.files.len();
        let is_worth = |part: &Part| if parts.len() < ENOUGH { size(part) > (total / 20).max(3) } else { size(part) * 2 > total };
        let Some(at) = (0..parts.len()).filter(|&i| has_folders(&parts[i]) && is_worth(&parts[i])).max_by_key(|&i| (size(&parts[i]), std::cmp::Reverse(i))) else { break };
        let part = parts.remove(at);
        let mut folders: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut own = Vec::new();
        for file in part.files {
            match below(name(file), &part.path).split_once('/') {
                Some((folder, _)) => folders.entry(if part.path.is_empty() { folder.into() } else { format!("{}/{folder}", part.path) }).or_default().push(file),
                None => own.push(file),
            }
        }
        if !own.is_empty() {
            parts.push(Part { path: part.path, files: own, kind: Kind::Own });
        }
        parts.extend(folders.into_iter().map(|(path, files)| Part { path, files, kind: Kind::Folder }));
    }
    parts.sort_by_key(|part| std::cmp::Reverse(part.files.len()));
    // In a flat project the files themselves are the areas: those that have the most to do with others.
    if parts.len() < FEW && !has_folders(&parts[0]) && parts[0].files.len() * 5 > total * 2 {
        let part = parts.remove(0);
        let mut files = part.files;
        files.sort_by_key(|&file| (std::cmp::Reverse(atlas.needs[file].len() + atlas.needed_by[file].len()), file));
        let rest = files.split_off((MOST - 1 - parts.len()).min(files.len()));
        parts.extend(files.into_iter().map(single));
        if rest.len() == 1 {
            parts.push(single(rest[0]));
        } else if !rest.is_empty() {
            parts.push(Part { path: part.path, files: rest, kind: Kind::Rest });
        }
    }
    if parts.len() > MOST {
        let files = parts.split_off(MOST - 1).into_iter().flat_map(|part| part.files).collect();
        parts.push(Part { path: inside.into(), files, kind: Kind::Rest });
    }
    parts
}

/// The areas of the project, or of one folder in it.
pub fn areas(atlas: &Atlas, inside: &str) -> Vec<Area> {
    let parts = split(atlas, inside);
    let last = |path: &str| path.rsplit('/').next().unwrap_or_default().to_string();
    let mut often: HashMap<String, usize> = HashMap::new();
    parts.iter().for_each(|part| *often.entry(last(&part.path)).or_default() += 1);
    let mut areas: Vec<Area> = parts
        .into_iter()
        .map(|Part { path, mut files, kind }| {
            files.sort_by_key(|&file| (std::cmp::Reverse(atlas.needed_by[file].len()), file));
            let short = last(&path);
            let title = match kind {
                Kind::Rest if path.is_empty() || path == inside => REST.into(),
                Kind::Rest => format!("the rest of {short}"),
                _ if path.is_empty() => "top level".into(),
                // Two folders with one name need the name of the folder around them.
                _ if often[&short] > 1 && path.contains('/') => path.rsplitn(3, '/').take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/"),
                _ => short,
            };
            // The file that speaks for a folder stands directly in it.
            let is_speaker = |name: &str| ["index", "mod", "main", "lib", "__init__"].contains(&crate::atlas::stem(below(name, &path)));
            let speaker = || files.iter().map(|&file| &atlas.nodes[file]).find(|node| node.is_told && is_speaker(&node.name));
            let about = match kind {
                Kind::File => {
                    Some(atlas.nodes[files[0]].about.clone()).filter(|about| !about.is_empty()).or_else(|| crate::atlas::language(&path).map(String::from)).unwrap_or_default()
                }
                Kind::Own if path.is_empty() => "files at the top of the project".into(),
                Kind::Own => format!("files directly in {path}"),
                Kind::Rest => "smaller parts and single files".into(),
                // What somebody has written about it comes first.
                Kind::Folder => match (atlas.told.get(&path), about::folder(&path)) {
                    (Some(told), _) => told.clone(),
                    (_, Some(known)) => known.into(),
                    _ => speaker().map_or_else(|| contents(atlas, &files), |node| node.about.clone()),
                },
            };
            Area {
                title,
                is_beside: kind == Kind::Rest || about::is_beside(&path),
                path,
                about,
                files,
                uses: Vec::new(),
                used_by: Vec::new(),
                row: 0,
                is_file: kind == Kind::File,
                is_folder: kind == Kind::Folder,
            }
        })
        .collect();
    let tables: Vec<usize> = (0..atlas.nodes.len()).filter(|&i| atlas.nodes[i].is_table).collect();
    if inside.is_empty() && !tables.is_empty() {
        let about = "where the data is stored".into();
        areas.push(Area {
            title: DATABASE.into(),
            path: String::new(),
            about,
            files: tables,
            uses: Vec::new(),
            used_by: Vec::new(),
            row: 0,
            is_beside: false,
            is_file: false,
            is_folder: false,
        });
    }
    connect(atlas, &mut areas);
    order(&mut areas);
    areas
}

/// What is in a folder, by its files: `button, dialog and 9 more`.
fn contents(atlas: &Atlas, files: &[usize]) -> String {
    let node = |file: usize| &atlas.nodes[file];
    if let [file] = files {
        return if node(*file).about.is_empty() { node(*file).name.rsplit('/').next().unwrap_or_default().into() } else { node(*file).about.clone() };
    }
    let mut names: Vec<&str> = Vec::new();
    for name in files.iter().map(|&file| crate::atlas::stem(node(file).name.rsplit('/').next().unwrap_or_default())) {
        if !names.contains(&name) && !["index", "mod", "main", "__init__"].contains(&name) {
            names.push(name);
        }
    }
    let more = files.len().saturating_sub(3);
    match names[..] {
        [] => String::new(),
        [a, b, c, ..] if more > 0 => format!("{a}, {b}, {c} and {more} more"),
        [ref first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        [one, ..] => one.into(),
    }
}

fn connect(atlas: &Atlas, areas: &mut [Area]) {
    let mut home = vec![usize::MAX; atlas.nodes.len()];
    for (i, area) in areas.iter().enumerate() {
        area.files.iter().for_each(|&file| home[file] = i);
    }
    let mut between: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    for &(from, to) in &atlas.links {
        let pair = (home[from], home[to]);
        if pair.0 != pair.1 && pair.0 != usize::MAX && pair.1 != usize::MAX {
            *between.entry(pair).or_default() += 1;
        }
    }
    for ((from, to), count) in between {
        areas[from].uses.push((to, count));
        areas[to].used_by.push((from, count));
    }
    for area in areas {
        area.uses.sort_by_key(|&(other, count)| (std::cmp::Reverse(count), other));
        area.used_by.sort_by_key(|&(other, count)| (std::cmp::Reverse(count), other));
    }
}

/// Gives every area its row. Areas can need each other in a circle, so first they are put in a line in which as few needs as possible
/// point upwards.
fn order(areas: &mut [Area]) {
    for area in areas.iter_mut() {
        area.is_beside |= area.used_by.is_empty() && area.uses.is_empty();
    }
    // Next to nothing nobody can stand.
    if areas.iter().all(|area| area.is_beside) {
        areas.iter_mut().for_each(|area| area.is_beside = false);
    }
    let mut left: Vec<usize> = (0..areas.len()).filter(|&i| !areas[i].is_beside).collect();
    let (mut front, mut back) = (Vec::new(), Vec::new());
    while !left.is_empty() {
        let sum = |links: &[(usize, u32)]| links.iter().filter(|link| left.contains(&link.0)).map(|link| link.1 as i64).sum::<i64>();
        let weights: Vec<(usize, i64, i64)> = left.iter().map(|&i| (i, sum(&areas[i].uses), sum(&areas[i].used_by))).collect();
        let next = if let Some(&(i, ..)) = weights.iter().find(|(_, uses, used)| *uses == 0 && *used > 0) {
            back.push(i);
            i
        } else {
            let Some(&(i, ..)) = weights.iter().max_by_key(|(i, uses, used)| (*used == 0, uses - used, std::cmp::Reverse(*i))) else { break };
            front.push(i);
            i
        };
        left.retain(|&i| i != next);
    }
    front.extend(back.into_iter().rev());
    let mut place = vec![usize::MAX; areas.len()];
    front.iter().enumerate().for_each(|(at, &i)| place[i] = at);
    let mut row = vec![0; areas.len()];
    for &i in &front {
        let own = |links: &[(usize, u32)]| links.iter().copied().filter(|link| !areas[link.0].is_beside).collect::<Vec<_>>();
        let users = own(&areas[i].used_by);
        let strongest = users.first().map_or(0, |link| link.1);
        for (user, count) in users {
            // A single import does not push a whole area down.
            if place[user] < place[i] && (count * 6 >= strongest || own(&areas[user].uses).first().is_some_and(|link| link.0 == i)) {
                row[i] = row[i].max(row[user] + 1);
            }
        }
    }
    let deepest = row.iter().copied().max().unwrap_or(0);
    for (i, area) in areas.iter_mut().enumerate() {
        area.row = match () {
            _ if area.is_beside => deepest.min(ROWS - 1) + 1,
            _ if deepest >= ROWS => (row[i] * (ROWS - 1) + deepest / 2) / deepest,
            _ => row[i],
        };
    }
    // A row can have become empty.
    let mut used: Vec<usize> = areas.iter().map(|area| area.row).collect();
    used.sort_unstable();
    used.dedup();
    areas.iter_mut().for_each(|area| area.row = used.iter().position(|row| *row == area.row).unwrap_or(0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::Node;

    fn project(files: &[&str], links: &[(usize, usize)]) -> Atlas {
        let mut atlas = Atlas { nodes: files.iter().map(|name| Node { name: name.to_string(), ..Node::default() }).collect(), links: links.to_vec(), ..Atlas::default() };
        (atlas.needs, atlas.needed_by) = (vec![Vec::new(); files.len()], vec![Vec::new(); files.len()]);
        for &(from, to) in links {
            atlas.needs[from].push(to);
            atlas.needed_by[to].push(from);
        }
        atlas
    }

    fn rows(areas: &[Area]) -> Vec<Vec<&str>> {
        let last = areas.iter().map(|area| area.row).max().unwrap();
        (0..=last).map(|row| areas.iter().filter(|area| area.row == row).map(|area| area.title.as_str()).collect()).collect()
    }

    #[test]
    fn whoever_uses_others_stands_above() {
        // In a small project every file has its own box, also when two of them need each other.
        let atlas = project(&["main.rs", "screen.rs", "color.rs", "app.rs", "tests/all.rs", "alone.rs"], &[(0, 3), (3, 1), (1, 2), (3, 2), (1, 3), (3, 1), (4, 1)]);
        assert_eq!(rows(&areas(&atlas, "")), vec![vec!["main.rs"], vec!["app.rs"], vec!["screen.rs"], vec!["color.rs"], vec!["all.rs", "alone.rs"]]);
    }

    #[test]
    fn opens_what_is_too_large() {
        let mut files: Vec<String> = (0..900).map(|i| format!("src/lib/{}/f{i}.ts", ["components", "hooks", "pages"][i % 3])).collect();
        files.extend((0..40).map(|i| format!("{}/g{i}.ts", ["api", "scripts", "server/x", "server/y"][i % 4])));
        files.push("setup.ts".into());
        let names: Vec<&str> = files.iter().map(String::as_str).collect();
        let found = areas(&project(&names, &[(0, 1), (2, 0), (900, 0)]), "");
        let titles: Vec<&str> = found.iter().map(|area| area.title.as_str()).collect();
        assert!(["components", "hooks", "pages", "api", "scripts", "top level"].iter().all(|name| titles.contains(name)) && !titles.contains(&"lib"), "{titles:?}");
        assert!(found.len() <= MOST && found.iter().map(|area| area.files.len()).sum::<usize>() == files.len());
        // One folder has the same kind of picture.
        let inside = areas(&project(&names, &[]), "src/lib/hooks");
        assert!(inside.len() == MOST && inside.iter().map(|area| area.files.len()).sum::<usize>() == 300, "{}", inside.len());
        assert!(areas(&project(&[], &[]), "").is_empty() && areas(&project(&["a.ts"], &[]), "").len() == 1);
    }
}
