//! Decides what to do with the command line. Anything that is not the chat screen goes straight to Codex.

use std::borrow::Cow;
use std::ffi::{CString, OsString};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

use crate::pty;

/// Codex commands without a chat screen.
const PLAIN: [&str; 33] = [
    "exec",
    "e",
    "review",
    "login",
    "logout",
    "mcp",
    "mcp-server",
    "plugin",
    "app-server",
    "remote-control",
    "app",
    "completion",
    "update",
    "doctor",
    "sandbox",
    "debug",
    "queue",
    "archive",
    "delete",
    "unarchive",
    "migrate-rollouts",
    "migrate-nfs-db",
    "exec-server",
    "features",
    "help",
    "apply",
    "a",
    "execpolicy",
    "cloud",
    "cloud-tasks",
    "responses-api-proxy",
    "stdio-to-uds",
    "tcp-tunnel",
];
const INFO: [&str; 4] = ["-h", "--help", "-V", "--version"];
/// Options with a value behind them, so the folder in `-C app` is not taken for the command `app`.
const WITH_VALUE: [&str; 21] = [
    "-c",
    "--config",
    "--enable",
    "--disable",
    "--remote",
    "--remote-auth-token-env",
    "--env",
    "-i",
    "--image",
    "-m",
    "--model",
    "--local-provider",
    "-p",
    "--profile",
    "-s",
    "--sandbox",
    "-C",
    "--cd",
    "--add-dir",
    "-a",
    "--ask-for-approval",
];
const OWN_SERVER: [&str; 4] = ["--no-daemon", "--remote", "--cloud", "agents"];

pub fn codex() -> String {
    std::env::var("MOONSTONE_CODEX").unwrap_or_else(|_| "codex".into())
}

fn is_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| !value.is_empty())
}

/// The arguments before `--`. What follows is a prompt.
fn options(args: &[OsString]) -> impl Iterator<Item = Cow<'_, str>> {
    args.iter().map(|arg| arg.to_string_lossy()).take_while(|arg| arg != "--")
}

/// Where Codex works: here, or in the folder behind `-C`.
pub fn folder(args: &[OsString]) -> PathBuf {
    let args: Vec<_> = options(args).collect();
    let behind = args.iter().position(|arg| arg == "-C" || arg == "--cd").and_then(|i| args.get(i + 1).map(|arg| &**arg));
    let named = behind.or_else(|| args.iter().find_map(|arg| arg.strip_prefix("--cd=").or(arg.strip_prefix("-C"))));
    let folder = std::env::current_dir().unwrap_or_default().join(named.unwrap_or_default());
    // `..` has no name and no branch of its own.
    folder.canonicalize().unwrap_or(folder)
}

/// The first word that is not an option or the value of one.
fn command(args: &[OsString]) -> Option<String> {
    let mut skip = false;
    options(args).find(|arg| !std::mem::replace(&mut skip, WITH_VALUE.contains(&&**arg)) && !arg.starts_with('-')).map(Cow::into_owned)
}

/// Becomes Codex itself. Only returns when that fails.
pub fn become_codex(args: &[OsString]) -> i32 {
    let error = Command::new(codex()).args(args).exec();
    if error.kind() == std::io::ErrorKind::NotFound {
        eprintln!("moonstone runs on top of Codex, and Codex is not installed yet.\nGet it with:  npm install -g @openai/codex");
    } else {
        eprintln!("moonstone could not start codex: {error}");
    }
    127
}

pub fn wants_plain(args: &[OsString]) -> bool {
    let screen = pty::is_terminal(0) && pty::is_terminal(1);
    !screen || std::env::var("MOONSTONE").is_ok_and(|value| value == "0") || has_no_screen(args)
}

fn has_no_screen(args: &[OsString]) -> bool {
    options(args).any(|arg| INFO.contains(&&*arg)) || command(args).is_some_and(|word| PLAIN.contains(&word.as_str()))
}

/// Without full color Codex draws differently, and so little is recognised that its own look is better.
pub fn has_color() -> bool {
    let value = |name| std::env::var(name).unwrap_or_default().to_lowercase();
    let full = ["truecolor", "24bit"].contains(&value("COLORTERM").as_str());
    full || ["orca", "ghostty", "iterm.app", "wezterm", "vscode", "warpterminal"].contains(&value("TERM_PROGRAM").as_str())
}

/// Orca runs each codex tab on its own server, but only knows the command name codex. Same rule and same name here.
pub fn join_orca(args: &mut Vec<OsString>) {
    if !is_set("ORCA_PANE_KEY") {
        return;
    }
    let isolate = std::env::var("ORCA_CODEX_ISOLATE").map_or(true, |value| value != "0");
    let own = options(args).any(|arg| OWN_SERVER.contains(&&*arg) || arg.starts_with("--remote="));
    if isolate && !own && knows_no_daemon() {
        args.insert(0, "--no-daemon".into());
    }
    let named = std::env::args_os().next().is_some_and(|name| name == "codex");
    if !named && let Ok(program) = std::env::current_exe() {
        // Orca reads the process name to know which agent runs in a tab.
        let _ = Command::new(program).arg0("codex").args(args.iter()).exec();
    }
}

/// Asking Codex takes a tenth of a second, so the answer is kept until Codex itself changes.
fn knows_no_daemon() -> bool {
    let Some(path) = find(&codex()) else { return false };
    let Ok(meta) = fs::metadata(&path) else { return false };
    let now = format!("{} {} {} {}\n", path.display(), meta.ino(), meta.size(), meta.mtime());
    let cache = cache_dir().map(|dir| dir.join("no-daemon"));
    if cache.as_ref().and_then(|file| fs::read_to_string(file).ok()).as_ref() == Some(&now) {
        return true;
    }
    let help = Command::new(&path).arg("--help").output().map(|output| output.stdout).unwrap_or_default();
    let known = String::from_utf8_lossy(&help).contains("--no-daemon");
    if known && let Some(file) = cache {
        let _ = file.parent().map(fs::create_dir_all);
        let _ = fs::write(file, now);
    }
    known
}

pub fn find(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        return Some(program.into());
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(program))
        .find(|path| CString::new(path.as_os_str().as_encoded_bytes()).is_ok_and(|path| unsafe { libc::access(path.as_ptr(), libc::X_OK) == 0 }) && path.is_file())
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

pub fn cache_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| Some(home()?.join(".cache"))).map(|dir| dir.join("moonstone"))
}

/// The speech helper lives next to the program.
pub fn voice_helper() -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.canonicalize().ok()?.with_file_name("moonstone-voice");
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_folder_codex_works_in() {
        let here = std::env::current_dir().unwrap().canonicalize().unwrap();
        let folder = |args: &[&str]| super::folder(&args.iter().map(OsString::from).collect::<Vec<_>>());
        assert_eq!(folder(&[]), here);
        for args in [&["-C", "src", "go"][..], &["-Csrc"], &["--cd=src"], &["--cd", "src/../src"]] {
            assert_eq!(folder(args), here.join("src"), "{args:?}");
        }
        assert_eq!(folder(&["--cd=/not/there"]), PathBuf::from("/not/there"));
        assert_eq!(folder(&["--", "-C", "src"]), here);
    }

    #[test]
    fn knows_the_chat_screen() {
        let plain = |line: &str| has_no_screen(&line.split(' ').map(OsString::from).collect::<Vec<_>>());
        for line in ["exec hello", "-m gpt exec hello", "resume --help", "--version", "-C app review", "mcp list"] {
            assert!(plain(line), "{line}");
        }
        for line in ["-C app", "-p debug", "resume", "resume --last", "fix the help page", "-- exec", "--image a", "-c a=b"] {
            assert!(!plain(line), "{line}");
        }
    }
}
