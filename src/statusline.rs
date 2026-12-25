//! The status bar. Codex asks for it through its own status line feature, so this is a tiny MCP server.
//! It is marked as visible to the app only: the model never sees it.

use std::io::{BufRead, Write};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

const URI: &str = "ui://moonstone/footer";
const RAM_EVERY: Duration = Duration::from_secs(5);

pub fn serve() {
    let mut ram = Ram::default();
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(request) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(id) = request.get("id") else { continue };
        let answer = match respond(request["method"].as_str().unwrap_or_default(), &request["params"], &mut ram) {
            Some(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            None => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}}),
        };
        if writeln!(out, "{answer}").and_then(|()| out.flush()).is_err() {
            return;
        }
    }
}

fn respond(method: &str, params: &Value, ram: &mut Ram) -> Option<Value> {
    let hidden = json!({"visibility": ["app"]});
    Some(match method {
        "initialize" => json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {"tools": {}, "resources": {}},
            "serverInfo": {"name": "moonstone", "version": env!("CARGO_PKG_VERSION")},
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": [{
            "name": "statusline",
            "title": "Moonstone",
            "description": "Draws the Moonstone status bar in the terminal footer.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": {"readOnlyHint": true},
            "_meta": {"ui": hidden, "openai/ui": {"visibility": ["app"], "entrypoints": [{"type": "statusline", "resourceUri": URI}]}},
        }]}),
        "tools/call" => json!({"content": [{"type": "text", "text": "This tool only draws the terminal footer."}]}),
        // Codex finds the footer through the tool above. Listing it here would show it to the model.
        "resources/list" => json!({"resources": []}),
        "resources/templates/list" => json!({"resourceTemplates": []}),
        "resources/read" => {
            let state = state(params);
            let tree = footer(&state, ram.free());
            json!({"contents": [{"uri": URI, "mimeType": "application/json", "text": tree.to_string()}]})
        }
        _ => return None,
    })
}

/// Codex sends what it knows about the session along with the request.
fn state(params: &Value) -> Value {
    params["_meta"]["com.openai/codex-statusline-state"].clone()
}

fn text(value: String, color: &str, bold: bool) -> Value {
    let props = if bold { json!({"color": color, "weight": "bold"}) } else { json!({"color": color}) };
    json!({"type": "text", "props": props, "children": [value]})
}

/// model | 5h | 7d | RAM | context
fn footer(state: &Value, ram: Option<u32>) -> Value {
    let model = &state["thread"]["model"];
    let words = [model["display_name"].as_str().unwrap_or("Codex"), model["reasoning_level"].as_str().unwrap_or_default()];
    let mut parts = vec![text(words.join(" ").trim().to_string(), "yellow", true)];
    parts.extend([(300, "5h"), (10080, "7d")].into_iter().filter_map(|(minutes, label)| limit(state, minutes, label)).map(|value| text(value, "white", false)));
    if let Some(free) = ram {
        let color = if free < 15 {
            "red"
        } else if free < 30 {
            "yellow"
        } else {
            "white"
        };
        parts.push(text(format!("RAM {free}% free"), color, false));
    }
    let context = &state["thread"]["usage"]["context"];
    if let Some(size) = context["context_window_size"].as_u64().filter(|&size| size > 0) {
        let used = context["used_tokens"].as_u64().unwrap_or(0);
        let share = context["used_percentage"].as_f64().unwrap_or(0.0) as u64;
        parts.push(text(format!("ctx {}/{} ({share}%)", short(used), short(size)), "white", false));
    }
    let mut children = Vec::new();
    for part in parts {
        if !children.is_empty() {
            children.push(text("|".into(), "white", false));
        }
        children.push(part);
    }
    json!({"type": "row", "props": {"gap": 1, "rowGap": 0, "wrap": "wrap"}, "children": children})
}

fn limit(state: &Value, minutes: u64, label: &str) -> Option<String> {
    // Codex can report several limits; the first is the one its own footer shows.
    let limits = state["account"]["rate_limits"].as_array()?;
    let window = limits.iter().flat_map(|limit| [&limit["primary_limit"], &limit["secondary_limit"]]).find(|window| window["window_minutes"].as_u64() == Some(minutes))?;
    let reset = window["resets_at"].as_f64().filter(|&at| at > 0.0).map(|at| format!(" ({})", countdown(at))).unwrap_or_default();
    Some(format!("{label} {}%{reset}", window["used_percent"].as_f64().unwrap_or(0.0).round()))
}

fn countdown(until: f64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |time| time.as_secs_f64());
    let left = (until - now) as i64;
    let (days, hours, minutes) = (left / 86400, left % 86400 / 3600, left % 3600 / 60);
    match (days, hours) {
        _ if left <= 0 => "now".into(),
        (0, 0) => format!("{minutes}m"),
        (0, _) => format!("{hours}h {minutes}m"),
        _ => format!("{days}d {hours}h"),
    }
}

fn short(tokens: u64) -> String {
    match tokens {
        1_000_000.. if tokens.is_multiple_of(1_000_000) => format!("{}M", tokens / 1_000_000),
        1_000_000.. => format!("{:.1}M", tokens as f64 / 1e6),
        1000.. => format!("{}k", tokens / 1000),
        _ => tokens.to_string(),
    }
}

#[derive(Default)]
struct Ram {
    asked: Option<Instant>,
    free: Option<u32>,
}

impl Ram {
    fn free(&mut self) -> Option<u32> {
        if self.asked.is_none_or(|at| at.elapsed() > RAM_EVERY) {
            self.asked = Some(Instant::now());
            self.free = free_memory();
        }
        self.free
    }
}

#[cfg(target_os = "macos")]
pub fn free_memory() -> Option<u32> {
    let mut level: libc::c_int = 0;
    let mut size = size_of_val(&level);
    let done = unsafe { libc::sysctlbyname(c"kern.memorystatus_level".as_ptr(), (&raw mut level).cast(), &mut size, std::ptr::null_mut(), 0) };
    (done == 0).then_some(level as u32)
}

#[cfg(not(target_os = "macos"))]
pub fn free_memory() -> Option<u32> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let read = |name: &str| info.lines().find_map(|line| line.strip_prefix(name)?.split_whitespace().next()?.parse::<u64>().ok());
    Some((read("MemAvailable:")? * 100 / read("MemTotal:")?.max(1)) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(tree: &Value) -> String {
        tree["children"].as_array().unwrap().iter().map(|part| part["children"][0].as_str().unwrap()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn shows_what_codex_knows() {
        let state = json!({
            "thread": {"model": {"display_name": "GPT", "reasoning_level": "medium"}, "usage": {"context": {"context_window_size": 258000, "used_tokens": 12090, "used_percentage": 4.7}}},
            "account": {"rate_limits": [{"primary_limit": {"window_minutes": 10080, "used_percent": 10.6, "resets_at": 1}}]},
        });
        assert_eq!(words(&footer(&state, Some(70))), "GPT medium | 7d 11% (now) | RAM 70% free | ctx 12k/258k (4%)");
    }

    #[test]
    fn never_fails_on_strange_input() {
        for state in [json!(null), json!([]), json!({"thread": 5, "account": {"rate_limits": "x"}})] {
            assert_eq!(words(&footer(&state, None)), "Codex");
        }
    }

    #[test]
    fn the_model_cannot_see_it() {
        let tools = respond("tools/list", &json!({}), &mut Ram::default()).unwrap();
        assert_eq!(tools["tools"][0]["_meta"]["ui"]["visibility"], json!(["app"]));
        assert_eq!(respond("resources/list", &json!({}), &mut Ram::default()).unwrap(), json!({"resources": []}));
    }
}
