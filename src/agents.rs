//! Finds the coding agents on this computer and adds CircuitForge to their settings.
use crate::active::{atomic, directory, home, mcp_config};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const NAME: &str = "circuitforge";

enum Format {
    /// Keys that lead to the server entry.
    Json(Vec<String>),
    /// Codex keeps one `[mcp_servers.name]` table per server.
    Toml,
}
struct Agent {
    id: String,
    name: String,
    file: PathBuf,
    format: Format,
    found: bool,
}

fn env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}
/// The Store version of Claude Desktop has its own copy of the roaming folder.
fn claude_desktop(roaming: &Path) -> PathBuf {
    env("LOCALAPPDATA")
        .and_then(|d| fs::read_dir(d.join("Packages")).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|d| {
            let name = d.file_name().to_string_lossy().into_owned();
            name.starts_with("Claude_") || name.contains(".Claude_")
        })
        .map(|d| d.path().join("LocalCache/Roaming/Claude"))
        .find(|d| d.is_dir())
        .unwrap_or_else(|| roaming.join("Claude"))
}
fn agents() -> Result<Vec<Agent>> {
    let home = home()?;
    let roaming = env("APPDATA").unwrap_or_else(|| home.join(".config"));
    let servers = || Format::Json(vec!["mcpServers".into(), NAME.into()]);
    let gemini = home.join(".gemini");
    let desktop = claude_desktop(&roaming);
    let code = home.join(".claude.json");
    let codex = env("CODEX_HOME").unwrap_or_else(|| home.join(".codex"));
    let copilot = env("COPILOT_HOME").unwrap_or_else(|| home.join(".copilot"));
    let mut all: Vec<Agent> = [
        (
            "antigravity",
            "Antigravity",
            gemini.join("config/mcp_config.json"),
            roaming.join("Antigravity").is_dir() || gemini.join("antigravity").is_dir(),
        ),
        (
            "claude",
            "Claude Desktop",
            desktop.join("claude_desktop_config.json"),
            desktop.is_dir(),
        ),
        (
            "claudecode",
            "Claude Code",
            code.clone(),
            home.join(".claude").is_dir(),
        ),
        (
            "cursor",
            "Cursor",
            home.join(".cursor/mcp.json"),
            home.join(".cursor").is_dir(),
        ),
        (
            "copilot",
            "GitHub Copilot in VS Code",
            copilot.join("mcp-config.json"),
            copilot.is_dir() || roaming.join("Code/User").is_dir(),
        ),
        (
            "gemini",
            "Gemini CLI",
            gemini.join("settings.json"),
            gemini.join("settings.json").is_file(),
        ),
        (
            "kiro",
            "Kiro",
            home.join(".kiro/settings/mcp.json"),
            home.join(".kiro").is_dir(),
        ),
    ]
    .into_iter()
    .map(|(id, name, file, found)| Agent {
        id: id.into(),
        name: name.into(),
        found: found || file.is_file(),
        file,
        format: servers(),
    })
    .collect();
    all.insert(
        3,
        Agent {
            id: "codex".into(),
            name: "Codex".into(),
            found: codex.is_dir(),
            file: codex.join("config.toml"),
            format: Format::Toml,
        },
    );
    // A folder's own entry wins over the personal one in Claude Code.
    let folders = fs::read(&code)
        .ok()
        .and_then(|b| parse(&b).ok())
        .and_then(|v| v["projects"].as_object().cloned())
        .unwrap_or_default();
    for (folder, settings) in folders {
        // Skip network folders, which can take long to answer.
        if folder.starts_with(r"\\") || folder.starts_with("//") {
            continue;
        }
        let short = Path::new(&folder)
            .file_name()
            .map_or(folder.clone(), |n| n.to_string_lossy().into_owned());
        if settings["mcpServers"].get(NAME).is_some() {
            all.push(Agent {
                id: format!("local:{folder}"),
                name: format!("Claude Code in {short}"),
                file: code.clone(),
                format: Format::Json(vec![
                    "projects".into(),
                    folder.clone(),
                    "mcpServers".into(),
                    NAME.into(),
                ]),
                found: true,
            });
        }
        let shared = Path::new(&folder).join(".mcp.json");
        if fs::read(&shared)
            .ok()
            .and_then(|b| parse(&b).ok())
            .is_some_and(|v| v["mcpServers"].get(NAME).is_some())
        {
            all.push(Agent {
                id: format!("folder:{folder}"),
                name: format!("Claude Code in {short}"),
                file: shared,
                format: servers(),
                found: true,
            });
        }
    }
    Ok(all)
}

fn body(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)
}
fn parse(bytes: &[u8]) -> Result<Value> {
    let b = body(bytes);
    if b.trim_ascii().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(b).context("its settings file has comments or a mistake")
}

// Settings files belong to someone else, so only the CircuitForge entry changes:
// key order, spacing and number formats around it stay as they are.
fn blank(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}
/// End of the JSON value that starts at `i`. The text must already have parsed.
fn end(b: &[u8], mut i: usize) -> usize {
    let (mut depth, mut text) = (0usize, false);
    while i < b.len() {
        match b[i] {
            b'\\' if text => i += 1,
            b'"' => {
                text = !text;
                if !text && depth == 0 {
                    return i + 1;
                }
            }
            _ if text => {}
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                if depth <= 1 {
                    return i + depth;
                }
                depth -= 1;
            }
            b',' if depth == 0 => return i,
            c if depth == 0 && c.is_ascii_whitespace() => return i,
            _ => {}
        }
        i += 1;
    }
    i
}
fn member(b: &[u8], open: usize, key: &str) -> Option<(usize, usize)> {
    let mut i = blank(b, open + 1);
    while b.get(i) == Some(&b'"') {
        let stop = end(b, i);
        let name: String = serde_json::from_slice(&b[i..stop]).ok()?;
        let from = blank(b, blank(b, stop) + 1);
        let to = end(b, from);
        if name == key {
            return Some((from, to));
        }
        i = blank(b, blank(b, to) + 1);
    }
    None
}
fn set_json(text: &str, keys: &[String], entry: &Value) -> Result<String> {
    let text = if text.trim().is_empty() { "{}\n" } else { text };
    let mut want: Value = serde_json::from_str(text)?;
    let mut spot = &mut want;
    for k in keys {
        spot = spot
            .as_object_mut()
            .context("the settings file has an unexpected layout")?
            .entry(k)
            .or_insert(json!({}));
    }
    *spot = entry.clone();

    let b = text.as_bytes();
    let mut at = blank(b, 0);
    let mut out = None;
    for (depth, key) in keys.iter().enumerate() {
        let last = depth + 1 == keys.len();
        let pad = |n: usize| "  ".repeat(n);
        let pretty = |v: &Value, n: usize| -> Result<String> {
            Ok(serde_json::to_string_pretty(v)?.replace('\n', &format!("\n{}", pad(n))))
        };
        match member(b, at, key) {
            Some((from, to)) if last => {
                out = Some(format!(
                    "{}{}{}",
                    &text[..from],
                    pretty(entry, depth + 1)?,
                    &text[to..]
                ));
            }
            Some((from, _)) => at = from,
            None => {
                let nested = keys[depth + 1..]
                    .iter()
                    .rev()
                    .fold(entry.clone(), |v, k| json!({ k: v }));
                let tail = if b.get(blank(b, at + 1)) == Some(&b'}') {
                    format!("\n{}{}", pad(depth), text[at + 1..].trim_start())
                } else {
                    format!(",{}", &text[at + 1..])
                };
                out = Some(format!(
                    "{}\n{}{}: {}{tail}",
                    &text[..=at],
                    pad(depth + 1),
                    json!(key),
                    pretty(&nested, depth + 1)?
                ));
                break;
            }
        }
    }
    let out = out.context("the settings file has an unexpected layout")?;
    ensure!(
        serde_json::from_str::<Value>(&out).ok() == Some(want),
        "the settings file has an unexpected layout"
    );
    Ok(out)
}

/// Lines of the CircuitForge table in a Codex config, header first.
fn toml_table(lines: &[&str]) -> Result<Option<(usize, usize)>> {
    let bare = |l: &str| l.replace([' ', '\t', '"', '\''], "");
    let is = |l: &str| {
        bare(l)
            .split('#')
            .next()
            .is_some_and(|l| l == format!("[mcp_servers.{NAME}]"))
    };
    let Some(from) = lines.iter().position(|l| is(l)) else {
        // Other valid spellings of the same table would clash with a new one.
        ensure!(
            !lines.iter().any(|l| {
                let l = bare(l);
                l.starts_with("mcp_servers=")
                    || l.starts_with("mcp_servers.")
                    || l.starts_with(&format!("{NAME}="))
                    || l.starts_with(&format!("{NAME}."))
                    || l.starts_with(&format!("[mcp_servers.{NAME}."))
            }),
            "config.toml has an MCP layout that must be edited by hand"
        );
        return Ok(None);
    };
    let to = lines[from + 1..]
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .map_or(lines.len(), |n| from + 1 + n);
    Ok(Some((from, to)))
}
fn toml_key(line: &str) -> (&str, &str) {
    let (k, v) = line.split_once('=').unwrap_or((line, ""));
    (k.trim(), v.trim())
}
fn get_toml(text: &str) -> Result<Option<Value>> {
    let lines: Vec<&str> = text.lines().collect();
    let Some((from, to)) = toml_table(&lines)? else {
        return Ok(None);
    };
    let mut v = json!({});
    for l in &lines[from + 1..to] {
        let (k, raw) = toml_key(l);
        if matches!(k, "command" | "args" | "enabled") {
            v[k] = match raw.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
                Some(literal) => json!(literal),
                None => serde_json::from_str(raw).unwrap_or(json!(raw)),
            };
        }
    }
    Ok(Some(v))
}
fn set_toml(text: &str, config: &Value) -> Result<String> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<&str> = text.lines().collect();
    // JSON strings and string lists are written the same way in TOML.
    let entry = [
        format!("command = {}", config["command"]),
        format!("args = {}", config["args"]),
    ];
    let header = format!("[mcp_servers.{NAME}]");
    match toml_table(&lines)? {
        Some((from, to)) => {
            let old = &lines[from + 1..to];
            ensure!(
                !old.iter().any(|l| {
                    let (k, v) = toml_key(l);
                    k == "args" && v.starts_with('[') && !v.contains(']')
                }),
                "config.toml has an MCP layout that must be edited by hand"
            );
            let kept = old
                .iter()
                .filter(|l| !matches!(toml_key(l).0, "command" | "args" | "enabled" | "url"));
            let table: Vec<&str> = entry
                .iter()
                .map(String::as_str)
                .chain(kept.copied())
                .collect();
            lines.splice(from + 1..to, table);
        }
        None => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push("");
            }
            lines.push(&header);
            lines.extend(entry.iter().map(String::as_str));
        }
    }
    Ok(lines.join(eol) + eol)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}
impl Agent {
    fn entry(&self) -> Result<Option<Value>> {
        let bytes = match fs::read(&self.file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        match &self.format {
            Format::Json(keys) => {
                let v = parse(&bytes)?;
                Ok(keys.iter().try_fold(&v, |v, k| v.get(k)).cloned())
            }
            Format::Toml => get_toml(std::str::from_utf8(body(&bytes))?),
        }
    }
    /// "new", "connected", "other" (another copy), "pinned" (one board) or "unreadable".
    fn status(&self) -> Value {
        let (state, detail) = match self.entry() {
            Err(e) => ("unreadable", e.to_string()),
            Ok(None) => ("new", String::new()),
            Ok(Some(v)) => {
                let command = v["command"].as_str().unwrap_or_default();
                let here = std::env::current_exe().is_ok_and(|e| same_file(&e, Path::new(command)));
                let off = v["disabled"] == true || v["enabled"] == false;
                let state = if v["args"] != json!(["mcp"]) {
                    "pinned"
                } else if off {
                    "off"
                } else if here {
                    "connected"
                } else {
                    "other"
                };
                let board = v["args"].as_array().into_iter().flatten();
                let board = board.filter_map(Value::as_str).find(|a| *a != "mcp");
                let detail = board.filter(|_| state == "pinned").unwrap_or(command);
                (state, detail.to_string())
            }
        };
        let file: PathBuf = self.file.components().collect();
        json!({"id":self.id,"name":self.name,"file":file,"state":state,"detail":detail})
    }
    fn connect(&self) -> Result<()> {
        let config = mcp_config()?;
        // Follow a linked settings file instead of replacing the link.
        let file = fs::canonicalize(&self.file).unwrap_or_else(|_| self.file.clone());
        let old = match fs::read(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            other => Some(other?),
        };
        let bytes = old.as_deref().unwrap_or_default();
        let text = std::str::from_utf8(body(bytes)).context("the settings file is not text")?;
        let new = match &self.format {
            Format::Json(keys) => {
                let mut entry = self.entry()?.filter(Value::is_object).unwrap_or(json!({}));
                let fields = entry.as_object_mut().unwrap();
                for k in ["disabled", "url", "serverUrl", "type"] {
                    fields.remove(k);
                }
                fields.insert("command".into(), config["command"].clone());
                fields.insert("args".into(), config["args"].clone());
                if self.id == "copilot" {
                    fields.insert("type".into(), json!("stdio"));
                    fields.entry("tools").or_insert(json!(["*"]));
                }
                set_json(text, keys, &entry)?
            }
            Format::Toml => set_toml(text, &config)?,
        };
        if new == text {
            return Ok(());
        }
        fs::create_dir_all(file.parent().context("settings folder")?)?;
        if old.is_some() {
            let dir = directory()?.join("agent-settings-backup");
            fs::create_dir_all(&dir)?;
            let kind = self.id.split(':').next().unwrap_or_default();
            let mut backup = tempfile::Builder::new()
                .prefix(&format!("{kind}-"))
                .suffix(".bak")
                .tempfile_in(dir)?;
            backup.write_all(bytes)?;
            backup.as_file().sync_all()?;
            backup.keep()?;
        }
        ensure!(
            fs::read(&file).ok() == old,
            "the settings changed at the same moment, try again"
        );
        let mark = &bytes[..bytes.len() - body(bytes).len()];
        atomic(&file, &[mark, new.as_bytes()].concat())
    }
}

/// Agents found on this computer and what each one starts now.
pub fn list() -> Result<Value> {
    Ok(agents()?
        .iter()
        .filter(|a| a.found)
        .map(Agent::status)
        .collect())
}
/// Connects the named agents. One failure does not stop the others.
pub fn connect(ids: &[&str]) -> Result<Value> {
    let all = agents()?;
    ids.iter()
        .map(|id| {
            let a = all
                .iter()
                .find(|a| a.id == *id)
                .with_context(|| format!("unknown agent {id}"))?;
            let error = a.connect().err().map(|e| e.to_string());
            Ok(json!({"id":a.id,"name":a.name,"file":a.file,"error":error}))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(k: &[&str]) -> Vec<String> {
        k.iter().map(|k| k.to_string()).collect()
    }
    #[test]
    fn json_changes_only_the_entry() {
        let k = keys(&["mcpServers", "circuitforge"]);
        let e = json!({"command":"C:\\a b\\x.exe","args":["mcp"]});
        // Order, odd spacing, numbers and escapes around the entry survive.
        let text = "{\r\n\t\"z\": 1.10, \"a\\\"{\": [\"}\", {\"q\":[]}],\r\n\t\"mcpServers\" : { \"other\":{\"command\":\"keep\"} }, \"big\":12345678901234567890\r\n}\r\n";
        let out = set_json(text, &k, &e).unwrap();
        for part in [
            "\"z\": 1.10, \"a\\\"{\": [\"}\", {\"q\":[]}],",
            "\"other\":{\"command\":\"keep\"} }, \"big\":12345678901234567890\r\n}\r\n",
        ] {
            assert!(out.contains(part), "{out}");
        }
        assert_eq!(set_json(&out, &k, &e).unwrap(), out);
        for text in [
            "",
            " \n",
            "{}",
            "{ }",
            "{\"mcpServers\":{}}",
            "{\"a\":-1}",
            "{\"mcpServers\":{\"circuitforge\":null},\"b\":true}",
        ] {
            let v: Value = serde_json::from_str(&set_json(text, &k, &e).unwrap()).unwrap();
            assert_eq!(v["mcpServers"]["circuitforge"], e, "{text}");
        }
        let folder = keys(&["projects", "C:/x", "mcpServers", "circuitforge"]);
        let text = r#"{"projects":{"C:/y":{},"C:/x":{"mcpServers":{"circuitforge":{"command":"old"}},"n":1}}}"#;
        let v: Value = serde_json::from_str(&set_json(text, &folder, &e).unwrap()).unwrap();
        assert_eq!(
            v["projects"]["C:/x"],
            json!({"mcpServers":{"circuitforge":e},"n":1})
        );
        for bad in [
            "{bad",
            "[]",
            "3",
            "{\"mcpServers\":[]}",
            "{\"mcpServers\":null}",
            "// c\n{}",
            "{\"mcpServers\":{},\"mcpServers\":{\"b\":1}}",
        ] {
            assert!(set_json(bad, &k, &e).is_err(), "{bad}");
        }
    }
    #[test]
    fn toml_adds_or_updates_one_table() {
        let c = json!({"command":"C:\\new\\x.exe","args":["mcp"]});
        let fresh = set_toml("model = \"m\"\r\n[projects.'c:\\a']\r\ntrust = 1", &c).unwrap();
        assert_eq!(
            fresh,
            "model = \"m\"\r\n[projects.'c:\\a']\r\ntrust = 1\r\n\r\n[mcp_servers.circuitforge]\r\ncommand = \"C:\\\\new\\\\x.exe\"\r\nargs = [\"mcp\"]\r\n"
        );
        assert_eq!(get_toml(&fresh).unwrap().unwrap(), c);
        assert_eq!(set_toml(&fresh, &c).unwrap(), fresh);
        let old = "[mcp_servers.\"circuitforge\"] # mine\ncommand = 'C:\\old.exe'\nenabled = false\nstartup_timeout_sec = 20\n\n[mcp_servers.circuitforge.env]\nA = \"1\"\n[tui]\nx = 1\n";
        assert_eq!(get_toml(old).unwrap().unwrap()["command"], "C:\\old.exe");
        assert_eq!(
            set_toml(old, &c).unwrap(),
            "[mcp_servers.\"circuitforge\"] # mine\ncommand = \"C:\\\\new\\\\x.exe\"\nargs = [\"mcp\"]\nstartup_timeout_sec = 20\n\n[mcp_servers.circuitforge.env]\nA = \"1\"\n[tui]\nx = 1\n"
        );
        for odd in [
            "mcp_servers = {}\n",
            "[mcp_servers]\ncircuitforge = { command = 'x' }\n",
            "[mcp_servers]\ncircuitforge.command = 'x'\n",
            "[mcp_servers.circuitforge]\nargs = [\n\"mcp\"]\n",
        ] {
            assert!(set_toml(odd, &c).is_err(), "{odd}");
        }
    }
}
