//! Agent activity feed: the MCP server appends one JSON line per tool call to
//! the project store, which every export in a chain shares. The workspace reads
//! it to follow an agent live. Read-only for the workspace; never authoritative.
use super::*;
use std::io::{Read, Seek, SeekFrom};

const FEED: &str = "agent-feed.jsonl";
const ROTATE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_READ: u64 = 256 * 1024;

impl Project {
    // One replaceable display cache, separate from immutable transaction candidates.
    // The feed stores only its digest. Readers ignore superseded frames.
    pub fn cache_frame(&self, rev: &str, frame: &Value) -> Result<String> {
        let mut frame = frame.clone();
        frame
            .as_object_mut()
            .context("invalid frame")?
            .remove("pads");
        let bytes = serde_json::to_vec(&json!({"board":self.path(),"revision":rev,"pcb":frame}))?;
        ensure!(bytes.len() <= 16 * 1024 * 1024, "display frame too large");
        let mut temp = tempfile::NamedTempFile::new_in(&self.store)?;
        temp.write_all(&bytes)?;
        temp.persist(self.store.join("agent-preview.json"))?;
        Ok(hash(&bytes))
    }
    pub fn frame(&self, id: &str) -> Result<Value> {
        let bytes = fs::read(self.store.join("agent-preview.json"))?;
        if hash(&bytes) != id {
            return Ok(Value::Null);
        }
        let mut data: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            data["board"] == json!(self.path()),
            "different preview project"
        );
        let mut model = self.scene()?;
        ensure!(data["revision"] == model["revision"], "stale display frame");
        for key in [
            "scene",
            "footprints",
            "nets",
            "layers",
            "tracks",
            "vias",
            "zones",
            "edge_bbox_size_nm",
        ] {
            model[key] = data["pcb"][key].take();
        }
        if data["pcb"]["schematics"].is_array() {
            model["schematics"] = data["pcb"]["schematics"].take();
        }
        model["follow"] = json!("preview");
        Ok(model)
    }

    fn feed_file(&self) -> PathBuf {
        self.store.join(FEED)
    }
    /// Where this project's feed is and what it last said (display only).
    pub fn feed_status(&self) -> Value {
        feed_status(&self.feed_file())
    }
    /// Note this project in the recent list, so a workspace on another
    /// project can point at the feed an agent is writing. Best effort.
    pub fn remember(&self) {
        let Some(file) = recent_file() else { return };
        let _ = (|| -> Result<()> {
            let board = json!(self.path());
            let mut list: Vec<Value> = fs::read(&file)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            list.retain(|b| b.is_string() && *b != board);
            list.insert(0, board);
            list.truncate(RECENT_MAX);
            let dir = file.parent().context("recent list folder")?;
            fs::create_dir_all(dir)?;
            let mut temp = tempfile::NamedTempFile::new_in(dir)?;
            temp.write_all(&serde_json::to_vec(&list)?)?;
            temp.persist(&file)?;
            Ok(())
        })();
    }
    /// Agent feeds of other projects the app already knows about: the recent
    /// list (workspace opens and MCP servers) and the given boards. Never
    /// scans folders. Newest event first; feeds without events are left out.
    pub fn other_feeds(&self, extra: &[PathBuf]) -> Vec<Value> {
        let mut boards: Vec<PathBuf> = extra.to_vec();
        if let Some(list) = recent_file()
            .and_then(|f| fs::read(f).ok())
            .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
        {
            boards.extend(list.iter().filter_map(|b| b.as_str()).map(PathBuf::from));
        }
        let mut seen = std::collections::HashSet::from([self.store.clone()]);
        let mut out: Vec<Value> = boards
            .iter()
            // Live projects own the store. Legacy exports share a sibling store.
            .filter_map(|b| {
                let root = b.parent()?;
                let live = root.join(".circuitforge");
                if live.join(FEED).is_file() {
                    Some(live)
                } else {
                    Some(root.parent()?.join(".circuitforge"))
                }
            })
            .filter(|s| seen.insert(s.clone()))
            .map(|s| feed_status(&s.join(FEED)))
            .filter(|s| s["last_t"].is_u64() && s["agent_board"].is_string())
            .collect();
        out.sort_by_key(|s| std::cmp::Reverse(s["last_t"].as_u64()));
        out.truncate(3);
        out
    }
    /// Append one event. Best effort: a feed failure never fails a tool call.
    pub fn record(&self, mut event: Value) {
        let _ = (|| -> Result<()> {
            fs::create_dir_all(&self.store)?;
            let path = self.feed_file();
            if fs::metadata(&path).is_ok_and(|m| m.len() > ROTATE_BYTES) {
                fs::rename(&path, self.store.join(format!("{FEED}.1")))?;
            }
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis() as u64;
            event["t"] = json!(ms);
            event["board"] = json!(self.path());
            let mut line = serde_json::to_vec(&event)?;
            line.push(b'\n');
            // One write per line on an append handle keeps lines whole for readers.
            fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?
                .write_all(&line)?;
            Ok(())
        })();
    }
    /// Complete events after a byte offset. A shorter file means it rotated,
    /// so reading restarts at 0 and `reset` tells the client.
    pub fn feed(&self, after: u64) -> Result<Value> {
        let path = self.feed_file();
        let Ok(mut f) = fs::File::open(&path) else {
            return Ok(json!({"events":[],"next":0,"reset":false}));
        };
        let len = f.metadata()?.len();
        let (start, reset) = if after > len {
            (0, true)
        } else {
            (after, false)
        };
        f.seek(SeekFrom::Start(start))?;
        let mut buf = Vec::new();
        f.take(MAX_READ).read_to_end(&mut buf)?;
        // Only whole lines; a line still being written is picked up next time.
        let whole = buf.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        let events: Vec<Value> = buf[..whole]
            .split(|&b| b == b'\n')
            .filter(|l| !l.is_empty())
            .filter_map(|l| serde_json::from_slice(l).ok())
            .collect();
        Ok(json!({"events":events,"next":start + whole as u64,"reset":reset}))
    }
    /// The staged candidate of a draft, shown read-only. Nothing is written.
    pub fn candidate_scene(&self, tx: &str) -> Result<Value> {
        ensure!(
            tx.len() == 64 && tx.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid transaction"
        );
        let dir = self.store.join(tx);
        let bytes = fs::read(dir.join("ticket.json"))?;
        ensure!(
            hash(&bytes) == tx && !dir.join("aborted").exists(),
            "expired or modified draft"
        );
        let ticket: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            ticket["project"] == json!(self.root) && ticket["board"] == self.name,
            "different project"
        );
        let root = dir.join("candidate");
        ensure!(
            root.join(&self.name).is_file(),
            "draft is no longer available"
        );
        let view = Project {
            root,
            name: self.name.clone(),
            store: self.store.clone(),
        };
        let mut scene = view.scene()?;
        ensure!(scene["revision"] == ticket["digest"], "candidate changed");
        scene["validation"] = ticket["validation"].clone();
        scene["follow"] = json!("draft");
        Ok(scene)
    }
}

const RECENT_MAX: usize = 20;
fn recent_file() -> Option<PathBuf> {
    // Unit tests must not depend on projects this machine's user has opened.
    if cfg!(test) {
        return None;
    }
    let base = std::env::var_os("CIRCUITFORGE_CACHE_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os(if cfg!(windows) {
                "LOCALAPPDATA"
            } else {
                "XDG_CACHE_HOME"
            })
            .map(PathBuf::from)
        })
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("CircuitForge/recent-projects.json"))
}
/// The feed file, whether it exists, the last event's time and board, and the
/// board the agent is on (a commit's output, else the event's board). Reads
/// only the tail and only those path and time fields.
fn feed_status(path: &Path) -> Value {
    let mut out = json!({"path": path, "exists": false, "last_t": null, "agent_board": null});
    let Ok(mut f) = fs::File::open(path) else {
        return out;
    };
    out["exists"] = json!(true);
    let len = f.metadata().map_or(0, |m| m.len());
    let mut buf = Vec::new();
    if f.seek(SeekFrom::Start(len.saturating_sub(64 * 1024)))
        .is_err()
        || f.read_to_end(&mut buf).is_err()
    {
        return out;
    }
    for line in buf.rsplit(|&b| b == b'\n') {
        let Ok(e) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if out["last_t"].is_null() {
            out["last_t"] = json!(e["t"].as_u64());
        }
        let at = match &e["output"] {
            Value::String(o) if e["tool"] == "transaction" => Some(o.as_str()),
            _ => e["board"].as_str(),
        };
        if let Some(at) = at.filter(|_| e["error"].is_null()) {
            out["agent_board"] = json!(at);
            break;
        }
    }
    out
}

/// Short, display-only summary of one MCP call. Never includes keys or file bodies.
pub fn summarize(tool: &str, args: &Value, data: &Value) -> Value {
    let mut e = json!({"tool": tool});
    if let Some(err) = data["error"].as_str() {
        e["error"] = json!(err.chars().take(300).collect::<String>());
    }
    let v = &data["validation"];
    if v.is_object() {
        e["allowed"] = v["allowed"].clone();
        e["unrouted"] = v["unrouted"].clone();
        e["new_errors"] = json!(v["new_or_uncertain"].as_array().map_or(0, |a| a.len()));
        let erc = &v["erc"];
        if erc.is_object() {
            e["erc_allowed"] = erc["allowed"].clone();
        }
        if let Some(p) = v["polarity"].as_array().or(erc["polarity"].as_array()) {
            e["polarity"] = json!(p.len());
        }
    }
    if matches!(tool, "draft" | "layout") {
        e["placements"] = json!(args["placements"].as_array().map_or(0, Vec::len));
    }
    match tool {
        "inspect" => {
            e["query"] = json!(args["query"].as_str().unwrap_or("summary"));
            e["filter"] = args["filter"].clone();
        }
        "draft" => {
            let mut parts = vec![];
            let (mut wires, mut removed) = (0, 0);
            for s in args["sheets"].as_array().into_iter().flatten() {
                for sym in s["symbols"].as_array().into_iter().flatten() {
                    parts.push(json!({
                        "reference": sym["reference"], "lib": sym["lib"],
                        "value": sym["value"], "new": sym["id"].is_null()
                    }));
                }
                wires += s["wires"].as_array().map_or(0, |a| a.len());
                removed += s["remove"].as_array().map_or(0, |a| a.len());
            }
            e["parts"] = json!(parts);
            e["wires"] = json!(wires);
            e["removed"] = json!(removed);
            e["moves"] = json!(args["moves"].as_array().map_or(0, |a| a.len()));
            e["copper"] = json!(
                ["remove", "tracks", "vias"]
                    .iter()
                    .filter_map(|k| args["copper"][k].as_array())
                    .map(Vec::len)
                    .sum::<usize>()
            );
            let routes = args["routes"].as_array();
            e["routes"] = json!(routes.map_or(0, |a| a.len()));
            e["vias"] = json!(v["transitions"].as_array().map_or(0, Vec::len));
            e["bends"] = json!(
                v["route_feedback"]["warnings"]
                    .as_array()
                    .map_or(0, Vec::len)
            );
            e["nets"] = json!(
                routes
                    .into_iter()
                    .flatten()
                    .map(|r| &r["net"])
                    .collect::<Vec<_>>()
            );
            e["zones"] = json!(args["zones"].as_array().map_or(0, Vec::len));
            e["zone_nets"] = json!(
                args["zones"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|z| &z["net"])
                    .collect::<Vec<_>>()
            );
            if let Some(z) = v["zones"].as_object() {
                e["islands"] = json!(
                    z["zones"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|z| z["fill"]["islands"].as_u64())
                        .sum::<u64>()
                );
                e["empty_zones"] = json!(
                    z["warnings"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|w| w["kind"] == "empty_fill")
                        .count()
                );
            }
            e["layout"] = json!(args["layout"].is_string());
            e["tx"] = data["transaction"].clone();
        }
        "preview" => e["tx"] = data["transaction"].clone(),
        "layout" => {
            e["footprints"] = json!(
                data["footprints"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|f| json!({"ref": f["ref"], "library": f["library"]}))
                    .collect::<Vec<_>>()
            );
        }
        "transaction" | "validate" => {
            e["action"] = args["action"].clone();
            e["tx"] = args["transaction"].clone();
            e["output"] = data["output"].clone();
            e["published"] = data["published"].clone();
        }
        "open" => e["revision"] = data["revision"].clone(),
        "manufacture" => {
            for k in ["output", "zip", "path"] {
                if data[k].is_string() {
                    e["output"] = data[k].clone();
                }
            }
        }
        _ => (),
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feed_status_and_other_feeds() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let board = |parent: &str, name: &str| -> Result<Project> {
            let folder = dir.path().join(parent).join(name);
            fs::create_dir_all(&folder)?;
            let file = folder.join(format!("{name}.kicad_pcb"));
            fs::write(&file, "")?;
            Project::new(file.to_str().unwrap())
        };
        let open = board("a", "Blank")?;
        let agent = board("b", "Dac")?;
        let status = open.feed_status();
        assert_eq!(status["exists"], false);
        assert!(status["last_t"].is_null());
        assert!(open.other_feeds(&[agent.path()]).is_empty());

        agent.record(json!({"tool":"inspect"}));
        agent.record(json!({"tool":"transaction","action":"commit","output":"X","secret":"k"}));
        agent.record(json!({"tool":"draft","error":"bad"}));
        let others = open.other_feeds(&[agent.path(), open.path()]);
        assert_eq!(others.len(), 1);
        let other = &others[0];
        assert!(other["last_t"].as_u64().unwrap() > 0);
        // A commit's output is where the agent is; a later failed call does not move it.
        assert_eq!(other["agent_board"], "X");
        assert_eq!(other["path"], json!(agent.store.join(FEED)));
        assert!(other.get("secret").is_none());

        fs::create_dir_all(&open.store)?;
        fs::write(open.feed_file(), "")?;
        let status = open.feed_status();
        assert_eq!(status["exists"], true);
        assert!(status["last_t"].is_null());
        Ok(())
    }
}
