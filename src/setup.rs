//! `moonstone setup`: adds the status bar to Codex's own settings, and `moonstone setup --undo` takes it out again.
//! Every line it adds ends with a mark, so undo removes exactly those. The result is read back before it is saved: when it does
//! not mean the same as before plus the status bar, nothing is written.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use toml::{Table, Value};

use crate::launch::home;

const MARK: &str = "# added by moonstone setup";

pub fn run(undo: bool) -> i32 {
    match change(undo) {
        Ok(message) => {
            println!("{message}");
            0
        }
        Err(error) => {
            eprintln!("moonstone setup changed nothing: {error}");
            1
        }
    }
}

fn change(undo: bool) -> io::Result<String> {
    let home = home().ok_or_else(|| io::Error::other("no home folder"))?;
    let dir = env::var_os("CODEX_HOME").filter(|dir| !dir.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".codex"));
    let file = dir.join("config.toml");
    let old = match fs::read_to_string(&file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        result => result?,
    };
    let program = env::current_exe()?.canonicalize()?;
    let new = match without(&old) {
        result if undo => result,
        Ok(clean) => with(&clean, &program),
        Err(_) => with(&old, &program),
    };
    let new = new.map_err(io::Error::other)?;
    if new == old {
        return Ok(if undo { "Nothing to undo. Your Codex settings hold nothing of Moonstone." } else { "Nothing to change. The status bar is already set up." }.into());
    }
    fs::create_dir_all(&dir)?;
    let backup = dir.join("config.toml.before-moonstone");
    if undo && new.is_empty() && !backup.exists() {
        // There was no file before setup.
        fs::remove_file(&file)?;
    } else {
        if !undo && file.exists() && !backup.exists() {
            fs::copy(&file, &backup)?;
        }
        replace(&file, &new)?;
    }
    let what = if undo { "Removed Moonstone from your Codex settings." } else { "Added the Moonstone status bar to your Codex settings." };
    let more = if undo { "" } else { "\nEverything else is unchanged. Type codex any time to use it without Moonstone.\nTo take this out again: moonstone setup --undo" };
    Ok(format!("{what}{more}"))
}

/// Writes next to the file first, so a crash can never leave half a config. Settings can hold keys, so nobody else may read the draft.
fn replace(file: &Path, text: &str) -> io::Result<()> {
    // Follow a link, for people who keep their settings in a dotfiles folder.
    let file = match file.canonicalize() {
        Err(error) if fs::symlink_metadata(file).is_ok() => return Err(error),
        result => result.unwrap_or_else(|_| file.to_path_buf()),
    };
    let meta = fs::metadata(&file).ok();
    if meta.as_ref().is_some_and(|meta| meta.permissions().readonly()) {
        return Err(io::Error::other("your config.toml is read-only"));
    }
    let draft = file.with_file_name(".config.toml.moonstone");
    let _ = fs::remove_file(&draft);
    let mut out = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&draft)?;
    out.write_all(text.as_bytes())?;
    if let Some(meta) = meta {
        out.set_permissions(meta.permissions())?;
    }
    out.sync_all()?;
    fs::rename(draft, file)
}

fn parse(config: &str) -> Result<Table, String> {
    config.parse::<Table>().map_err(|error| format!("your config.toml cannot be read. {}", error.message()))
}

/// An empty table says nothing, so it does not count as a difference.
fn meaning(mut table: Table) -> Table {
    table.retain(|_, value| {
        if let Value::Table(inner) = value {
            *inner = meaning(std::mem::take(inner));
            return !inner.is_empty();
        }
        true
    });
    table
}

fn get<'a>(table: &'a Table, path: &str) -> Option<&'a Value> {
    let (first, rest) = path.split_once('.')?;
    rest.split('.').try_fold(table.get(first)?, |value, part| value.get(part))
}

fn is_mine(line: &str) -> bool {
    line.trim_end().ends_with(MARK)
}

/// The settings without the lines of `with`, byte for byte.
fn without(config: &str) -> Result<String, String> {
    if !config.lines().any(is_mine) {
        return Ok(config.into());
    }
    let mut expected = parse(config)?;
    for line in config.lines().filter(|line| is_mine(line)) {
        if !line.contains(['=', '[']) && line.trim() != MARK {
            return Err(format!("a line in your config.toml has the mark of moonstone but is not from it: {line}"));
        }
    }
    let kept: Vec<&str> = config.split_inclusive('\n').filter(|line| !is_mine(line)).collect();
    let mut text = kept.concat();
    if !config.ends_with('\n') && config.lines().last().is_some_and(is_mine) {
        text.truncate(text.trim_end_matches(['\r', '\n']).len());
    }
    // Take the same settings out of what was read, and compare.
    for (path, key, _) in entries(Path::new("")) {
        let marked = config.lines().any(|line| is_mine(line) && line.split('=').next().is_some_and(|name| name.trim().rsplit('.').next() == Some(key)));
        if marked && let Some(table) = path.split('.').try_fold(&mut expected, |table, part| table.get_mut(part)?.as_table_mut()) {
            table.remove(key);
        }
    }
    let left = parse(&text)?;
    // A server without a command would keep Codex from starting.
    let broken = get(&left, "mcp_servers.moonstone").is_some_and(|server| server.get("command").is_none() && server.get("url").is_none());
    if broken || meaning(left) != meaning(expected) {
        return Err(format!("there are other settings between its lines or for its server. Please remove [mcp_servers.moonstone] and the lines that end with\n  {MARK}"));
    }
    Ok(text)
}

/// Where each setting goes, its name and its value.
fn entries(program: &Path) -> [(&'static str, &'static str, String); 6] {
    // A JSON string is a TOML string too.
    let program = serde_json::Value::from(program.display().to_string()).to_string();
    [
        ("tui", "status_line_provider", r#"{ server = "moonstone", tool = "statusline" }"#.into()),
        // Codex folds a finished turn into one line, and the whole chat jumps. Like this its steps stay where they are.
        ("tui", "collapse_turn_details", "false".into()),
        ("tui.effects", "starfield", "false".into()),
        ("tui.effects", "welcome", "false".into()),
        ("mcp_servers.moonstone", "command", program),
        ("mcp_servers.moonstone", "args", r#"["statusline"]"#.into()),
    ]
}

/// Only nicer to look at, not needed.
fn is_extra(path: &str, key: &str) -> bool {
    path == "tui.effects" || key == "collapse_turn_details"
}

/// Adds what is missing. The same table can be written in many ways in TOML, so the first way that reads back right is taken.
fn with(config: &str, program: &Path) -> Result<String, String> {
    let mut text = config.to_string();
    let entries = entries(program);
    let before = parse(config)?;
    let ours = |path: &str| {
        entries
            .iter()
            .filter(|entry| entry.0 == path && !is_extra(entry.0, entry.1))
            .all(|(path, key, value)| get(&before, &format!("{path}.{key}")).is_some_and(|now| format!("x = {value}").parse::<Table>().is_ok_and(|table| table["x"] == *now)))
    };
    if get(&before, "tui.status_line_provider").is_some() && !ours("tui") {
        return Err("you already have a status bar of your own. To use this one, take status_line_provider out of your config.toml first".into());
    }
    if get(&before, "mcp_servers.moonstone").is_some() && !ours("mcp_servers.moonstone") {
        return Err("your config.toml already has another MCP server called moonstone".into());
    }
    for (path, key, value) in &entries {
        let now = parse(&text)?;
        if get(&now, &format!("{path}.{key}")).is_some() {
            continue;
        }
        let mut wanted = now;
        let table = path.split('.').try_fold(&mut wanted, |table, part| table.entry(part).or_insert_with(|| Value::Table(Table::new())).as_table_mut());
        if let Some(table) = table {
            table.insert((*key).into(), format!("x = {value}").parse::<Table>().map_err(|error| error.to_string())?["x"].clone());
        }
        let found = ways(&text, path, key, value).into_iter().find(|new| parse(new).is_ok_and(|table| table == wanted) && without(new).as_deref() == Ok(config));
        match found {
            Some(new) => text = new,
            None if is_extra(path, key) => {}
            None => {
                let lines: Vec<String> = entries.iter().filter(|(path, key, _)| !is_extra(path, key)).map(|(path, key, value)| format!("  {path}.{key} = {value}")).collect();
                return Err(format!("your config.toml is written in a way it does not know. You can add this yourself:\n{}", lines.join("\n")));
            }
        }
    }
    Ok(text)
}

/// The ways to write one setting: below its table, below the table around it, in a new table at the end, or on top of the file.
fn ways(config: &str, path: &str, key: &str, value: &str) -> Vec<String> {
    let line_end = if config.contains("\r\n") { "\r\n" } else { "\n" };
    let below = |table: &str, name: &str| {
        let lines: Vec<&str> = config.split_inclusive('\n').collect();
        let headers = lines.iter().enumerate().filter(|(_, line)| header(line) == Some(table)).map(|(at, _)| at);
        headers
            .map(|at| {
                let (before, after) = (lines[..=at].concat(), lines[at + 1..].concat());
                if before.ends_with('\n') { format!("{before}{name} = {value} {MARK}{line_end}{after}") } else { format!("{before}{line_end}{name} = {value} {MARK}") }
            })
            .collect::<Vec<_>>()
    };
    let mut ways = below(path, key);
    if let Some((outer, inner)) = path.split_once('.') {
        ways.extend(below(outer, &format!("{inner}.{key}")));
    }
    let table = [MARK.to_string(), format!("[{path}] {MARK}"), format!("{key} = {value} {MARK}")].join(line_end);
    ways.push(if config.is_empty() || config.ends_with('\n') { format!("{config}{table}{line_end}") } else { format!("{config}{line_end}{table}") });
    ways.push(format!("{path}.{key} = {value} {MARK}{line_end}{config}"));
    ways
}

/// The name in a `[table]` line.
fn header(line: &str) -> Option<&str> {
    line.trim().split('#').next()?.trim().strip_prefix('[')?.strip_suffix(']').map(|name| name.trim().trim_matches('"'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRAM: &str = "/bin/moonstone";

    fn added(config: &str) -> String {
        let new = with(config, Path::new(PROGRAM)).unwrap_or_else(|error| panic!("{config:?}: {error}"));
        assert_eq!(without(&new).unwrap(), config, "undo must restore every byte");
        assert_eq!(with(&new, Path::new(PROGRAM)).unwrap(), new, "a second time changes nothing");
        new
    }

    #[test]
    fn any_way_to_write_it() {
        for config in [
            "",
            "model = \"gpt\"\n\n[tui]\ntheme = \"x\"\n\n[mcp_servers.linear]\ncommand = \"a\"\n",
            "model = \"gpt\"",
            "model = \"gpt\"\n\n\n",
            "a = 1\r\n[tui]\r\ntheme = \"x\"\r\n",
            "[tui]",
            "tui.theme = \"dark\"\n[features]\na = true\n",
            "[tui]\neffects.starfield = true\n",
            "[tui]\neffects = { starfield = true }\n",
            "[\"tui\"]\ntheme = \"x\"\n",
            "[ tui ] # mine\ntheme = \"x\"\n",
            "[tui.effects]\nother = 1\n",
            "developer_instructions = \"\"\"\n## moonstone\n[tui]\nbe kind # moonstone\n\"\"\"\n# moonstone\n",
            "[tui]\nstatus_line = [\n  \"a\",\n  [\"b\"],\n]\n",
        ] {
            let table = parse(&added(config)).unwrap();
            assert_eq!(get(&table, "tui.status_line_provider.server").and_then(Value::as_str), Some("moonstone"), "{config:?}");
            assert_eq!(get(&table, "mcp_servers.moonstone.command").and_then(Value::as_str), Some(PROGRAM), "{config:?}");
        }
    }

    #[test]
    fn respects_what_is_already_there() {
        for config in [
            "[tui]\nstatus_line_provider = { server = \"mine\" }\n",
            "[tui]\nstatus_line_provider.server = \"mine\"\n",
            "[tui]\nstatus_line = [\n  [\"b\"],\n]\nstatus_line_provider = { server = \"mine\" }\n",
            "[mcp_servers.moonstone]\ncommand = \"mine\"\n",
            "[mcp_servers.moonstone]\nurl = \"http://x\"\n",
        ] {
            assert!(with(config, Path::new(PROGRAM)).is_err(), "{config:?}");
        }
        let table = parse(&added("[tui.effects]\nstarfield = true\n")).unwrap();
        assert_eq!(get(&table, "tui.effects.starfield"), Some(&Value::Boolean(true)));
    }

    /// Codex cannot start with a server that has no command.
    #[test]
    fn never_leaves_half_a_server() {
        let new = added("");
        for more in ["[mcp_servers.moonstone.tools.statusline]\napproval_mode = \"approve\"\n", "[mcp_servers.moonstone.env]\nA = \"b\"\n"] {
            let config = new.clone() + more;
            assert!(without(&config).is_err(), "{more}");
            assert_eq!(with(&config, Path::new(PROGRAM)).unwrap(), config);
        }
        assert!(without(&new.replace(&format!("[mcp_servers.moonstone] {MARK}"), "[mcp_servers.moonstone]")).is_err());
    }

    #[test]
    fn leaves_the_rest_alone() {
        assert!(with("tui = { theme = \"dark\" }\n", Path::new(PROGRAM)).is_err());
        assert!(with("this is not toml", Path::new(PROGRAM)).is_err());
        let own = "# moonstone\na = 1 # moonstone\n";
        assert_eq!(without(own).unwrap(), own);
        // A setting someone added under a table of ours would land in another table.
        let new = added("") + "extra = 1\n";
        assert!(without(&new).is_err());
    }
}
