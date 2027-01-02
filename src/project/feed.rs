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
            "This preview belongs to another project"
        );
        let mut model = self.scene()?;
        ensure!(data["revision"] == model["revision"], CHANGED);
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
            event["session"] = json!(session());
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
            "This draft is no longer available"
        );
        let ticket: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            ticket["project"] == json!(self.root) && ticket["board"] == self.name,
            "This draft belongs to another project"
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
        ensure!(
            scene["revision"] == ticket["digest"],
            "This draft was changed on disk. Run the checks again"
        );
        scene["validation"] = ticket["validation"].clone();
        scene["follow"] = json!("draft");
        Ok(scene)
    }
}

/// Tells one run of an agent's server from the next, for the progress display.
fn session() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        let start = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        format!("{}-{start}", std::process::id())
    })
}
/// Findings of a review or export in short sentences.
fn findings(v: &Value, most: usize) -> Vec<String> {
    let all = v.as_array().map_or(&[][..], Vec::as_slice);
    let mut out: Vec<String> = all
        .iter()
        .take(most)
        .map(|f| {
            let text = ["message", "description", "error", "kind", "type"]
                .iter()
                .find_map(|k| f[*k].as_str())
                .unwrap_or("finding");
            match f["reference"].as_str() {
                Some(r) if !text.contains(r) => format!("{r}: {text}"),
                // Only a bare kind, such as copper_edge_clearance, has no spaces.
                _ if !text.contains(' ') => text.replace('_', " "),
                _ => text.to_owned(),
            }
        })
        .collect();
    if all.len() > most {
        out.push(format!("and {} more", all.len() - most));
    }
    out
}

/// Why a draft cannot be saved, in short sentences.
pub fn reasons(v: &Value) -> Vec<String> {
    const MOST: usize = 8;
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut out = vec![];
    let mut open = 0;
    let found = list(&v["new_or_uncertain"])
        .into_iter()
        .chain(list(&v["blocking_findings"]))
        .chain(list(&v["erc"]["new_or_uncertain"]));
    for f in found {
        if f["type"] == "unconnected_items" {
            open += 1;
            continue;
        }
        let items: Vec<String> = list(&f["items"])
            .iter()
            .filter_map(|i| i["description"].as_str().map(str::to_owned))
            .collect();
        let at = &f["items"][0]["pos"];
        let place = match (at["x"].as_f64(), at["y"].as_f64()) {
            (Some(x), Some(y)) => format!(" at {x}, {y} mm"),
            _ => String::new(),
        };
        let what = f["description"].as_str().or(f["type"].as_str());
        out.push(format!(
            "{}: {}{place}",
            what.unwrap_or("finding"),
            items.join(" / ")
        ));
    }
    if open > 0 {
        out.insert(
            0,
            format!("{open} connection(s) lost their copper or were never routed"),
        );
    } else if v["autoroute"].is_object() && v["unrouted"].as_u64().unwrap_or(0) > 0 {
        out.insert(
            0,
            format!("the autorouter left {} connection(s) open", v["unrouted"]),
        );
    }
    if let Some(reason) = v["zones"]["reason"].as_str() {
        out.push(reason.to_owned());
    }
    let more = out.len().saturating_sub(MOST);
    out.truncate(MOST);
    if more > 0 {
        out.push(format!("and {more} more"));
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
        e["can_save"] = v["can_save"].clone();
        e["unrouted"] = v["unrouted"].clone();
        e["routing"] = v["routing"].clone();
        e["silk"] = v["silk_overlaps"].clone();
        if v["allowed"] == false {
            e["reasons"] = json!(reasons(v));
        }
        e["new_errors"] = json!(v["new_or_uncertain"].as_array().map_or(0, |a| a.len()));
        let erc = &v["erc"];
        if erc.is_object() {
            e["erc_allowed"] = erc["allowed"].clone();
        }
        if let Some(p) = v["polarity"].as_array().or(erc["polarity"].as_array()) {
            e["polarity"] = json!(p.len());
        }
    }
    if data["saved_state"].is_object() && tool == "transaction" {
        e["saved"] = data["saved_state"].clone();
    }
    if matches!(tool, "draft" | "layout") {
        e["placements"] = json!(args["placements"].as_array().map_or(0, Vec::len));
    }
    match tool {
        "inspect" => {
            e["query"] = json!(args["query"].as_str().unwrap_or("summary"));
            e["filter"] = args["filter"].clone();
            if data["status"].is_string() {
                e["status"] = data["status"].clone();
                e["todo"] = data["todo_total"].clone();
                // Only missing copper and broken rules are errors. The rest of a
                // review is advice.
                let (wrong, notes): (Vec<Value>, Vec<Value>) = data["todo"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .partition(|t| matches!(t["kind"].as_str(), Some("unrouted" | "drc")));
                e["findings"] = json!(findings(&json!(wrong), 8));
                e["notes"] = json!(findings(&json!(notes), 40));
            }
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
                ["remove", "tracks", "vias", "zones"]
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
            e["sheets"] = json!(args["sheets"].as_array().map_or(0, Vec::len));
            e["sync_pcb"] = json!(args["sync_pcb"] == true);
            e["autoroute"] = json!(args["autoroute"].is_object());
            e["outline"] = json!(args["board"].is_object());
            e["amends"] = args["amend"]["transaction"].clone();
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
            // Findings the user has to accept before files are made.
            if data["needs_acceptance"].is_array() {
                e["findings"] = json!(findings(&data["issues"], 8));
            }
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
