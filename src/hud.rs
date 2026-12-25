//! What stands around the reactor on an empty screen. Every number is real and comes from this computer.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::statusline::free_memory;

pub const FACTS: usize = 4;

/// Name and value, from the upper left to the lower right.
pub fn facts(model: Option<&str>, here: &Path, voice: bool) -> [(&'static str, String); FACTS] {
    let place = match branch(here) {
        Some(branch) => ("BRANCH", branch),
        None => ("FOLDER", here.file_name().map_or("/".into(), |name| name.to_string_lossy().into_owned())),
    };
    [
        ("MODEL", model.unwrap_or("Codex").into()),
        place,
        ("MEMORY", free_memory().map_or("unknown".into(), |free| format!("{free}% free"))),
        ("VOICE", if voice { "hold space · /talk" } else { "off" }.into()),
    ]
}

/// The branch of the repository around this folder, read from its own small file. Git itself is never started.
fn branch(folder: &Path) -> Option<String> {
    let mark = folder.ancestors().map(|dir| dir.join(".git")).find(|mark| mark.exists())?;
    let dir = if mark.is_dir() {
        mark
    } else {
        // A worktree has a file here that names the real place.
        let text = short(&mark)?;
        mark.parent()?.join(PathBuf::from(text.strip_prefix("gitdir:")?.trim()))
    };
    let head = short(&dir.join("HEAD"))?;
    let head = head.trim();
    Some(head.strip_prefix("ref: refs/heads/").map_or_else(|| head.chars().take(8).collect(), String::from))
}

/// These files have one line. Anything else could be a trap in a folder from somewhere.
fn short(file: &Path) -> Option<String> {
    if !fs::metadata(file).ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    fs::File::open(file).ok()?.take(4096).read_to_string(&mut text).ok()?;
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_branch_without_git() {
        let dir = std::env::temp_dir().join(format!("moonstone-hud-{}", std::process::id()));
        let tree = dir.join("tree/deep");
        fs::create_dir_all(dir.join("repo/.git/worktrees/tree")).unwrap();
        fs::create_dir_all(&tree).unwrap();
        fs::write(dir.join("repo/.git/HEAD"), "ref: refs/heads/feat/one\n").unwrap();
        fs::write(dir.join("repo/.git/worktrees/tree/HEAD"), "0123456789abcdef\n").unwrap();
        fs::write(dir.join("tree/.git"), format!("gitdir: {}\n", dir.join("repo/.git/worktrees/tree").display())).unwrap();
        assert_eq!(branch(&dir.join("repo")).as_deref(), Some("feat/one"));
        assert_eq!(branch(&tree).as_deref(), Some("01234567"));
        std::os::unix::fs::symlink("/dev/zero", dir.join("tree/deep/.git")).unwrap();
        assert_eq!(branch(&tree), None);
        fs::remove_dir_all(dir).unwrap();
    }
}
