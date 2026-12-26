use crate::project::Project;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufRead};
pub fn call(p: &Project, name: &str, a: Value) -> Result<Value> {
    dispatch(p, name, a, |_, _| {})
}

// Decode again only on failure, isolating the offending field and array index.
// Do not echo user values from serde errors into the display feed.
fn shape(key: &str) -> anyhow::Error {
    let (kind, sample) = match key {
        "sheets" => (
            "array of sheet edits",
            r#"[{"file":"Blank.kicad_sch","no_connect":["U1.5"]}]"#,
        ),
        "symbols" => (
            "array of symbol edits",
            r#"[{"lib":"CircuitForge:Resistor","reference":"R1","value":"4k7","xy":[25400000,25400000],"angle":0}]"#,
        ),
        "connect" => ("array of pin links", r#"[{"from":"R1.1","to":"C1.2"}]"#),
        "labels" => ("array of pin labels", r#"[{"pin":"R1.1","text":"GND"}]"#),
        "paths" | "wires" => (
            "array of point lists",
            "[[[25400000,25400000],[38100000,25400000]]]",
        ),
        "junctions" => ("array of points", "[[25400000,25400000]]"),
        "no_connect" => ("array of pin IDs", r#"["U1.5"]"#),
        "remove" => (
            "array of UUIDs",
            r#"["00000000-0000-4000-8000-000000000001"]"#,
        ),
        "placements" => (
            "array of footprint poses",
            r#"[{"reference":"J1","x_nm":25000000,"y_nm":30000000,"rotation":0}]"#,
        ),
        "moves" => (
            "array of moves",
            r#"[{"revision":"<revision>","id":"<uuid>","x_nm":25000000,"y_nm":30000000}]"#,
        ),
        "routes" => (
            "array of tracks",
            r#"[{"net":"GND","layer":"F.Cu","width_nm":250000,"points":[[20000000,20000000],[25000000,20000000]]}]"#,
        ),
        "copper" => (
            "object with remove, tracks and vias",
            r#"{"remove":["<uuid>"],"tracks":[{"id":"<uuid>","points":[[20000000,20000000],[25000000,20000000]]}],"vias":[{"id":"<uuid>","xy_nm":[25000000,20000000]}]}"#,
        ),
        "zones" => (
            "array of pours",
            r#"[{"net":"GND","layer":"F.Cu","clearance_nm":250000,"outline":[[20000000,20000000],[30000000,20000000],[20000000,30000000]]}]"#,
        ),
        "autoroute" => ("routing options object", r#"{"passes":3}"#),
        "fab_profile" => ("profile ID", r#""generic_2layer""#),
        "sync_pcb" => ("boolean", "true"),
        "not_placed" => ("array of references", r#"["J3"]"#),
        "accept" => (
            "array of changes the user agreed to",
            r#"["outline_changed"]"#,
        ),
        "layout" => ("digest string", r#""<cf_layout digest>""#),
        "revision" => ("revision string", r#""<cf_inspect revision>""#),
        "file" => ("sheet filename", r#""Blank.kicad_sch""#),
        _ => (
            "supported argument in a JSON object",
            r#"{"revision":"<cf_inspect revision>"}"#,
        ),
    };
    anyhow::anyhow!("invalid {key}, expected {kind}, example {sample}")
}
fn draft_error(a: &Value) -> anyhow::Error {
    let invalid = |key: &str, v: Value| {
        let mut single = json!({"revision":"","moves":[],"routes":[],"sheets":[]});
        single[key] = v;
        serde_json::from_value::<crate::project::Draft>(single).is_err()
    };
    for (key, v) in a.as_object().into_iter().flatten() {
        if !invalid(key, v.clone()) {
            continue;
        }
        if let Some(items) = v.as_array() {
            for (i, item) in items.iter().enumerate() {
                if !invalid(key, json!([item])) {
                    continue;
                }
                if key == "sheets"
                    && let Some(obj) = item.as_object()
                {
                    if !item["file"].is_string() {
                        return shape("file").context(format!("sheets[{i}].file"));
                    }
                    for (field, val) in obj {
                        let mut sheet = json!({"file":"Blank.kicad_sch"});
                        sheet[field] = val.clone();
                        if invalid(key, json!([sheet])) {
                            return shape(field).context(format!("sheets[{i}].{field}"));
                        }
                    }
                }
                return shape(key).context(format!("{key}[{i}]"));
            }
        }
        return shape(key);
    }
    shape("revision")
}

/// Start from an earlier draft: the new call holds only what changes. `drop`
/// removes items by index, everything else replaces or joins the old input.
fn amend(p: &Project, mut a: Value) -> Result<(Value, bool)> {
    let Some(request) = a.as_object_mut().and_then(|o| o.remove("amend")) else {
        return Ok((a, false));
    };
    let tx = request["transaction"].as_str().context(
        r#"amend expected {"transaction":"<cf_draft transaction>","drop":{"routes":[2]}}"#,
    )?;
    let mut old = p.draft_input(tx)?;
    ensure!(
        a["revision"] == old["revision"],
        "the project changed after draft {}. Start a new draft",
        &tx[..8]
    );
    let sheet_key = |k: &str| {
        matches!(
            k,
            "symbols"
                | "wires"
                | "remove"
                | "junctions"
                | "paths"
                | "connect"
                | "labels"
                | "no_connect"
        )
    };
    for (key, list) in request["drop"].as_object().into_iter().flatten() {
        let mut gone = list
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| v.as_u64().map(|v| v as usize))
            .collect::<Option<Vec<_>>>()
            .with_context(|| format!("drop.{key} expected zero-based positions, such as [2]"))?;
        gone.sort_unstable();
        gone.dedup();
        let target = if sheet_key(key) {
            ensure!(
                old["sheets"].as_array().is_some_and(|s| s.len() == 1),
                "drop.{key} needs a draft with one sheet"
            );
            &mut old["sheets"][0][key.as_str()]
        } else {
            ensure!(
                matches!(key.as_str(), "routes" | "zones" | "moves" | "placements"),
                "drop accepts routes, zones, moves, placements and the lists of a sheet"
            );
            &mut old[key.as_str()]
        };
        let items = target
            .as_array_mut()
            .with_context(|| format!("that draft has no {key}"))?;
        for i in gone.into_iter().rev() {
            ensure!(
                i < items.len(),
                "that draft has {} {key}, no position {i}",
                items.len()
            );
            items.remove(i);
        }
    }
    // Items with the same name replace the old one. Others are added.
    fn join(old: &mut Value, new: &Value, name: Option<&str>) {
        if !old.is_array() {
            *old = json!([]);
        }
        let list = old.as_array_mut().unwrap();
        for item in new.as_array().into_iter().flatten() {
            let same = name.and_then(|n| {
                list.iter()
                    .position(|o| !item[n].is_null() && o[n] == item[n])
            });
            match same {
                Some(i) => list[i] = item.clone(),
                None => list.push(item.clone()),
            }
        }
    }
    for (key, v) in a.as_object().context("arguments")? {
        match key.as_str() {
            "placements" => join(&mut old[key.as_str()], v, Some("reference")),
            "moves" => join(&mut old[key.as_str()], v, Some("id")),
            "routes" | "zones" => join(&mut old[key.as_str()], v, None),
            "copper" => {
                for (k, name) in [
                    ("remove", None),
                    ("tracks", Some("id")),
                    ("vias", Some("id")),
                ] {
                    if v[k].is_array() {
                        join(&mut old["copper"][k], &v[k], name);
                    }
                }
            }
            "sheets" => {
                for sheet in v.as_array().into_iter().flatten() {
                    let sheets = old["sheets"].as_array_mut().context("sheets")?;
                    let Some(at) = sheets.iter().position(|s| s["file"] == sheet["file"]) else {
                        sheets.push(sheet.clone());
                        continue;
                    };
                    for (k, items) in sheet.as_object().context("sheet edit")? {
                        if sheet_key(k) {
                            let name = (k == "symbols").then_some("reference");
                            join(&mut sheets[at][k.as_str()], items, name);
                        }
                    }
                }
            }
            _ => old[key.as_str()] = v.clone(),
        }
    }
    let layout_again = old["layout"].is_string() && a["layout"].is_null();
    Ok((old, layout_again))
}

/// The saved board as `crate::diagram` draws it.
fn board_frame(p: &Project, revision: &Value) -> Result<Value> {
    let mut frame = p.scene()?;
    frame["pads"] = p.board()?;
    ensure!(
        frame["revision"] == *revision && frame["pads"]["revision"] == *revision,
        crate::project::CHANGED
    );
    Ok(frame)
}
fn point(v: &Value) -> Option<[f64; 2]> {
    Some([v[0].as_f64()?, v[1].as_f64()?])
}
/// The board area around a part or net in mm, with room to see its surroundings.
fn area(frame: &Value, name: &str) -> Result<[f64; 4]> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let parts = list(&frame["pads"]["footprints"]);
    let part = parts.iter().find(|f| f["ref"] == name || f["id"] == name);
    let mut points = vec![];
    for f in &parts {
        for pad in list(&f["pads"]) {
            let wanted = part.map_or(pad["net"] == name, |p| p["id"] == f["id"]);
            if let Some(at) = point(&pad["xy_nm"]).filter(|_| wanted) {
                let size = point(&pad["size"]).unwrap_or_default();
                let r = size[0].max(size[1]) / 2.;
                points.push(at.map(|v| v / 1e6 - r));
                points.push(at.map(|v| v / 1e6 + r));
            }
        }
    }
    if part.is_none() {
        for t in list(&frame["scene"]["tracks"]) {
            if t["net"] == name {
                points.extend(list(&t["points"]).iter().filter_map(point));
            }
        }
        for v in list(&frame["scene"]["vias"]) {
            if v["net"] == name {
                points.extend(point(&v["xy"]));
            }
        }
    }
    ensure!(
        !points.is_empty(),
        "no part, UUID or net named {name} on the board"
    );
    let edge = |i: usize, pick: fn(f64, f64) -> f64, from: f64| {
        points.iter().map(|p| p[i]).fold(from, pick)
    };
    let (lo, hi) = (f64::INFINITY, f64::NEG_INFINITY);
    Ok([
        edge(0, f64::min, lo) - 2.5,
        edge(1, f64::min, lo) - 2.5,
        edge(0, f64::max, hi) + 2.5,
        edge(1, f64::max, hi) + 2.5,
    ])
}
fn picture(
    p: &Project,
    revision: &Value,
    a: &Value,
    mut preview: impl FnMut(&str, &Value),
) -> Result<Value> {
    let mut frame = board_frame(p, revision)?;
    let mut region = vec![];
    if let Some(v) = a["region_nm"].as_array() {
        ensure!(a["filter"].is_null(), "use region_nm or filter, not both");
        region = v
            .iter()
            .filter_map(|n| n.as_i64().map(|n| n as f64 / 1e6))
            .collect();
        ensure!(
            v.len() == 4
                && region.len() == 4
                && region[2] - region[0] >= 0.5
                && region[3] - region[1] >= 0.5,
            "region_nm needs [x0, y0, x1, y1] at least 500000 nm apart"
        );
    } else if let Some(name) = a["filter"].as_str() {
        region = area(&frame, name)?.to_vec();
    }
    if let Some(layer) = a["layer"].as_str() {
        ensure!(
            frame["layers"]
                .as_array()
                .is_some_and(|l| l.iter().any(|x| x == layer))
                && layer.ends_with(".Cu"),
            "layer must be a copper layer of this board"
        );
    }
    frame["view"] = json!({"region":region,"layer":a["layer"]});
    preview(revision.as_str().unwrap_or_default(), &frame);
    Ok(json!({
        "revision":revision,"layer":a["layer"],
        "region_nm":(!region.is_empty()).then(|| region.iter().map(|v| (v * 1e6).round() as i64).collect::<Vec<_>>())
    }))
}
fn review(
    p: &Project,
    revision: &Value,
    a: &Value,
    mut preview: impl FnMut(&str, &Value),
) -> Result<Value> {
    let rev = revision.as_str().context("no revision")?;
    let new = serde_json::from_value(json!({
        "currents_a":a.get("currents_a").unwrap_or(&json!({})),
        "power_w":a.get("power_w").unwrap_or(&json!({})),
        "temp_rise_c":a["temp_rise_c"]
    }))
    .ok()
    .context(
        r#"expected numbers in ampere and watt, example {"currents_a":{"VCC":0.5},"power_w":{"U1":0.8}}"#,
    )?;
    let mut v = p.final_review(rev, &new, a["restart"] == true)?;
    let marks = v["marks_mm"].take();
    v.as_object_mut().unwrap().remove("marks_mm");
    let mut frame = board_frame(p, revision)?;
    let mut shown = vec![json!("whole board, rings numbered like todo[].mark")];
    frame["view"] = json!({"marks":marks});
    preview(rev, &frame);
    let back = |k: &str| {
        frame["scene"][k]
            .as_array()
            .is_some_and(|t| t.iter().any(|t| t["layer"] == "B.Cu"))
    };
    if back("tracks") || back("zones") {
        shown.push(json!("B.Cu only, seen through the board"));
        frame["view"] = json!({"layer":"B.Cu"});
        preview(rev, &frame);
    }
    // Close-ups of up to three spots that no earlier close-up already covers.
    let mut seen: Vec<[f64; 2]> = vec![];
    for (i, at) in marks.as_array().into_iter().flatten().enumerate() {
        let Some([x, y]) = point(at) else { continue };
        let covered = |c: &[f64; 2]| (c[0] - x).abs() < 7. && (c[1] - y).abs() < 4.5;
        if seen.len() == 3 || seen.iter().any(covered) {
            continue;
        }
        seen.push([x, y]);
        shown.push(json!(format!("close-up around mark {}", i + 1)));
        frame["view"] = json!({"region":[x - 8., y - 5.5, x + 8., y + 5.5],"marks":marks});
        preview(rev, &frame);
    }
    v["pictures"] = json!(shown);
    Ok(v)
}
/// A committed board change that left no open connection.
fn finished_routing(ticket: &Value) -> bool {
    let used = |k: &str| match &ticket[k] {
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => o
            .values()
            .any(|v| v.as_array().is_none_or(|a| !a.is_empty())),
        v => !v.is_null() && v != false,
    };
    ticket["validation"]["unrouted"] == 0
        && ["routes", "copper", "zones", "moves", "layout", "autoroute"]
            .into_iter()
            .any(used)
}

fn dispatch(
    p: &Project,
    name: &str,
    a: Value,
    mut preview: impl FnMut(&str, &Value),
) -> Result<Value> {
    let field = |s: &str| a[s].as_str().context("missing string field");
    match name {
        "inspect" => {
            let mut v = p.inspect()?;
            let q = a["query"].as_str().unwrap_or("summary");
            if matches!(q, "erc" | "connectivity") {
                return p.electrical(
                    v["revision"].as_str().context("no revision")?,
                    q,
                    a["filter"].as_str(),
                    a["offset"].as_u64().unwrap_or(0) as usize,
                );
            }
            if q == "full" {
                return Ok(v);
            }
            match q {
                "sheet" => return p.sheet(a["filter"].as_str()),
                "board" => return p.board(),
                "image" => return picture(p, &v["revision"], &a, preview),
                "review" => return review(p, &v["revision"], &a, preview),
                "validation" => return p.baseline(v["revision"].as_str().context("no revision")?),
                "library" => {
                    return p.catalog(&a, &v["revision"], false);
                }
                _ => (),
            }
            v.as_object_mut().unwrap().remove("path");
            let mut fps = v["footprints"].take();
            v["footprint_count"] = json!(fps.as_array().unwrap().len());
            if q == "summary" {
                v["net_count"] = json!(v["nets"].as_array().unwrap().len());
                v.as_object_mut().unwrap().retain(|k, _| {
                    !matches!(k.as_str(), "nets" | "rules" | "footprints" | "schematics")
                });
                v["operations"] = json!([
                    "inspect",
                    "preview",
                    "draft",
                    "layout",
                    "validate",
                    "commit",
                    "abort",
                    "undo",
                    "status",
                    "open",
                    "manufacture"
                ]);
                v["board"] = json!(p.path());
                v["saved_state"] = p.saved_state();
                return Ok(v);
            }
            if matches!(q, "rules" | "schematics" | "nets") {
                return Ok(json!({"revision":v["revision"],"data":v[q]}));
            }
            ensure!(q == "footprints", "unknown query");
            let items = fps.as_array_mut().unwrap();
            if let Some(s) = a["filter"].as_str() {
                items.retain(|x| {
                    x["ref"] == s
                        || x["id"] == s
                        || x["pads"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|pad| pad["net"] == s)
                })
            }
            let start = a["offset"].as_u64().unwrap_or(0) as usize;
            ensure!(start <= items.len(), "invalid offset");
            let end = items.len().min(start + 25);
            Ok(
                json!({"revision":v["revision"],"items":items[start..end],"total":items.len(),"next":(end<items.len()).then_some(end)}),
            )
        }
        "manufacture" => {
            let revision = field("revision")?;
            let list = |key: &str| -> Result<Vec<String>> {
                a.get(key).map_or(Ok(vec![]), |v| {
                    serde_json::from_value(v.clone())
                        .with_context(|| format!("{key} expected an array of strings"))
                })
            };
            let mut v = p.manufacture(revision, &list("accept")?, &list("outputs")?)?;
            if v["output"].is_null() {
                return Ok(v);
            }
            if !p.reviewed(revision) {
                v["final_review"] = json!("Not done for this revision. Run cf_inspect review.");
            }
            Ok(v)
        }
        "preview" => p.preview(serde_json::from_value(a)?),
        "draft" => {
            let mut a = a;
            for sheet in a
                .get_mut("sheets")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if !sheet.is_object() {
                    continue;
                }
                for symbol in sheet
                    .as_object_mut()
                    .unwrap()
                    .get_mut("symbols")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    let Some(fields) = symbol.as_object_mut() else {
                        continue;
                    };
                    for key in ["Manufacturer", "MPN", "Voltage", "Tolerance", "Dielectric"] {
                        if let Some(value) = fields.remove(key) {
                            ensure!(
                                value.is_string(),
                                "sheets[].symbols[].{key} expected a string, for example Manufacturer = Acme, MPN = C123, Voltage = 16V, Tolerance = 5%, Dielectric = X7R"
                            );
                            let properties = fields
                                .entry("properties")
                                .or_insert_with(|| json!({}))
                                .as_object_mut()
                                .context(
                                    "properties expected an object, e.g. {\"Voltage\":\"16V\"}",
                                )?;
                            ensure!(
                                properties.insert(key.to_owned(), value).is_none(),
                                "specify {key} directly or in properties, not both"
                            );
                        }
                    }
                }
            }
            for key in ["moves", "routes", "sheets"] {
                if a.get(key).is_none() {
                    a[key] = json!([]);
                }
            }
            let (a, layout_again) = amend(p, a)?;
            let mut draft = crate::project::Draft::deserialize(&a).map_err(|_| draft_error(&a))?;
            draft.layout_again = layout_again;
            let mut v = p.draft_with_preview(draft, |rev, staged, copper| {
                if let Ok(mut frame) = staged.scene() {
                    frame.as_object_mut().unwrap().retain(|k, _| {
                        matches!(
                            k.as_str(),
                            "scene"
                                | "schematics"
                                | "footprints"
                                | "nets"
                                | "layers"
                                | "tracks"
                                | "vias"
                                | "zones"
                                | "edge_bbox_size_nm"
                        )
                    });
                    if copper && let Ok(pads) = staged.board() {
                        frame["pads"] = pads;
                    }
                    preview(rev, &frame);
                }
            })?;
            if v["validation"]["can_save"] == false {
                v["blocked_by"] = json!(crate::project::reasons(&v["validation"]));
                v["next_step"] = json!(
                    "The user asked for the saved outline. Leave out board to keep it. If the parts do not fit, tell the user and offer smaller parts, parts on both sides, more layers or a larger board. Only after the user agrees to another outline, send this draft again with accept:[\"outline_changed\"]."
                );
            } else if v["validation"]["allowed"] != true {
                v["errors"] = json!(crate::project::reasons(&v["validation"]));
                v["next_step"] = json!(
                    "This draft has new errors, see errors. It can be saved. Correct small mistakes first: cf_draft with the same revision, amend {transaction, drop} and the corrected items. If you stop or go on with another part of the design, commit it so that the work is kept, tell the user which errors are left, and fix them in a later draft."
                );
            } else if v["validation"]["not_placed"].is_array() {
                v["next_step"] = json!(NO_ROOM);
            } else if v["validation"]["sheets_fitted"]
                .as_array()
                .is_some_and(|l| l.iter().any(|p| p["moved_nm"] != json!([0, 0])))
            {
                v["next_step"] = json!(
                    "The drawing was moved into the frame of its sheet, see validation.sheets_fitted. After the commit read the new positions with cf_inspect before you add to it."
                );
            } else if v["validation"]["routing"] == "not routed" {
                v["next_step"] = json!(
                    "This placement is not routed yet. Commit it now, then add tracks and pours in later drafts."
                );
            }
            Ok(v)
        }
        "layout" => {
            let placements: Vec<_> = a
                .get("placements")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|_| shape("placements"))?
                .unwrap_or_default();
            let loads = serde_json::from_value(json!({
                "currents_a":a.get("currents_a").unwrap_or(&json!({})),
                "temp_rise_c":a["temp_rise_c"]
            }))
            .ok()
            .context(r#"currents_a expected ampere per net, example {"VCC":0.5}"#)?;
            let size = &a["board"];
            let round = size["diameter_nm"].as_i64();
            let area = match (size["width_nm"].as_i64(), size["height_nm"].as_i64(), round) {
                (Some(w), Some(h), None) => Some([w, h]),
                (None, None, Some(d)) => Some([d, d]),
                (None, None, None) if size.is_null() => None,
                _ => anyhow::bail!("board needs width_nm and height_nm, or diameter_nm alone"),
            };
            let options = circuitforge_core::board::LayoutOptions {
                area,
                round: round.is_some(),
                spread: a["spread"] == true,
                not_placed: serde_json::from_value(
                    a.get("not_placed").cloned().unwrap_or(json!([])),
                )
                .map_err(|_| shape("not_placed"))?,
                ..Default::default()
            };
            let mut v = p.layout(field("revision")?, &placements, &loads, &options)?;
            preview(field("revision")?, &v);
            let o = v.as_object_mut().unwrap();
            o.remove("scene");
            for f in o["footprints"].as_array_mut().unwrap() {
                f.as_object_mut().unwrap().remove("pads");
            }
            if v["not_placed"].is_array() {
                v["next_step"] = json!(NO_ROOM);
            }
            Ok(v)
        }
        "validate" => p.transaction(field("transaction")?, "validate", ""),
        "transaction" => {
            let (tx, action) = (field("transaction")?, field("action")?);
            let mut v = p.transaction(tx, action, a["digest"].as_str().unwrap_or(""))?;
            if action != "commit" {
                return Ok(v);
            }
            let ticket = p.transaction(tx, "status", "")?["preview"].take();
            let state = &ticket["validation"]["state"];
            let count = |k: &str| state[k].as_u64().unwrap_or(0);
            let (errors, open) = (count("drc_errors") + count("erc_errors"), count("unrouted"));
            v["saved_state"] = state.clone();
            if open > 0 {
                v["routing"] = json!("not routed");
            }
            if errors > 0 {
                v["errors"] = json!(crate::project::reasons(&ticket["validation"]));
            }
            if let Some(left) = crate::project::left_open(state) {
                let todo = match (errors > 0, open > 0) {
                    (true, true) => "Fix the errors and route the board",
                    (true, false) => "Fix the errors",
                    _ => "Route the board",
                };
                v["next_step"] = json!(format!(
                    "Saved with {left}. {todo} next, and tell the user what is still open. Do not call the board finished: it cannot be manufactured before that."
                ));
            } else if finished_routing(&ticket) {
                v["next_step"] = json!(
                    "All connections are routed. Before you report the board as finished, inspect summary for the new revision and run cf_inspect review with currents_a and power_w."
                );
            }
            Ok(v)
        }
        _ => anyhow::bail!("unknown command"),
    }
}
const NO_ROOM: &str = "The parts in not_placed have no free place inside the outline and are left out. Nothing was put off the board. To save the others first, pass the same placements and not_placed to cf_draft. Then ask the user to choose: smaller parts, parts on both sides, more layers or a larger board. Do not change the outline without asking.";
/// Sent once at initialize; MCP hosts (Claude Code, Codex) add it to the agent's context.
const INSTRUCTIONS: &str = "CircuitForge edits a saved KiCad project through checked transactions. \
Live mode follows the open CircuitForge project. On project_changed inspect again before editing. Work in the bound project; do not copy it to another folder or change the MCP configuration to another project unless the user asks. \
Work in this order and do not skip ahead. \
1 Task: restate inputs, outputs, voltages, currents and board size. Ask the user about anything important that is missing. \
2 Parts list: write down ALL parts at once before any lookup: reference, value, rating, package and purpose, including connectors, protection, decoupling, test points and mounting holes. If you have web search, take values, pinout, polarity and limits from the datasheet or a reference circuit and cite it. \
3 Lookup: look the whole list up in batches with cf_inspect library (up to 32 entries per call in filters or ids, full:true for pin names and functions, item packages for verified packages). Confirm package and pins of every part, then show the finished list to the user. Return to the list only when a check shows that a part is missing or wrong, and tell the user why. \
4 Currents: state the continuous current of every power net. Decide which nets get a pour. Ground should be a pour, not long tracks. \
5 Schematic: draw the whole sheet, read the validation and commit it. \
6 Placement: run cf_layout with currents_a and all placements, spread:true to move overlapping parts apart. power_nets in the result gives the track width for each net and the nets that still need a current. Stage it with cf_draft layout and the same placements, without routes, and commit it. Open connections are allowed here and marked not routed. The same two calls add parts to a board that already has some: saved parts stay where they are, so list placements for the new ones only. Parts named in not_placed did not fit: tell the user and offer smaller parts, both sides, more layers or a larger board. The outline the user asked for stays. Another shape or size is blocked until the user agrees and you pass accept:[\"outline_changed\"]. \
7 Routing: add zones and routes in later drafts using the returned pad coordinates. Use the suggested widths. Give the user a reason for every wider track. \
8 Review: run cf_inspect review, fix what it finds, then report. \
Every step: cf_inspect summary (revision), cf_draft, read validation, cf_transaction commit with the digest, cf_inspect summary for the new revision (cf_open output for legacy pinned sessions). \
When a draft has errors, read errors and correct only that: cf_draft with amend {transaction, drop:{routes:[2]}} and the corrected items. Do not send the whole draft again. A commit saves work with errors too. Never leave work uncommitted when you stop: commit it, tell the user the errors and open connections that are left, and fix them in later drafts. Only blocked_by stops a commit, and it needs the user's decision. \
LED and diode 1=K (cathode), 2=A (anode). Battery and polarized capacitor 1=+, 2=-. Review polarity warnings. Absence of a warning does not prove polarity. \
Coordinates are integer nanometres, y down; place schematic symbols on a 1270000 nm grid with room between them for names and labels. Review validation.crowded_symbols. Keep a schematic compact, inside x=15..280, y=15..160 mm of its A4 sheet, or up to x=400, y=245 on A3 when it is large. A drawing that does not fit gets a larger sheet, and one on a sheet that was still empty moves to the middle: validation.sheets_fitted tells by how much. \
Place by function, keeping decoupling capacitors at their supply pins. Leave routing channels, check pin orientation, prefer straight and 45-degree segments, bevel sharp corners, minimize vias, and revise route_feedback warnings before committing. For a suggested_replacement_nm, replace that one vertex with the two suggested points, update later via indices and rerun checks. For layer changes use routes[].vias at point indices after the first, or on the last point to end a track at a plane, selecting drill and diameter from board and fabrication rules. \
Zones need a named net and an explicit clearance_nm. Zone copper counts as a connection, so unrouted can reach 0 without tracks. Review the filled image and validation.zones: thermal relief spokes, empty fills and islands. Do not rely on a zone to join pads it cannot reach. \
In the final review work out the current of each power net and the heat of each regulator, transistor, driver and power resistor, and pass them as currents_a and power_w. Look at the pictures, zoom in with cf_inspect image where something looks thin, crowded or cut off, then fix the todo list: widen tracks, add parallel vias, add or enlarge pours. Commit and review again until status is clear or stop. Tell the user which loads you assumed, what is unknown and what you left open. The heat numbers are estimates, not a simulation. \
cf_manufacture may answer needs_acceptance. Show those findings to the user and pass accept only for what the user agreed to. \
Never report a board as routed unless validation.unrouted is 0. Passing DRC/ERC does not mean a design is manufacturable or electrically correct.";
fn schema() -> Value {
    let string = json!({"type":"string"});
    let int = json!({"type":"integer"});
    let copper_layer = json!({"type":"string","enum":circuitforge_core::board::router::LAYERS});
    let currents =
        json!({"type":"object","additionalProperties":{"type":"number","minimum":0,"maximum":100}});
    let profiles: Vec<String> = crate::project::quality::profiles()
        .0
        .into_iter()
        .map(|p| p.id)
        .collect();
    let placements = json!({"type":"array","maxItems":200,"items":{
        "type":"object","additionalProperties":false,
        "required":["reference","x_nm","y_nm","rotation"],
        "properties":{"reference":string,"x_nm":{"type":"integer","multipleOf":5000},
        "y_nm":{"type":"integer","multipleOf":5000},
        "edge":{"type":"string","enum":["left","right","top","bottom"]},"rotation":{"type":"integer","enum":[0,90,180,270]}}
    }});
    let routes = json!({"type":"array","items":{"type":"object","additionalProperties":false,
    "required":["net","layer","width_nm","points"],"properties":{
        "net":string,"layer":copper_layer,
        "width_nm":{"type":"integer","minimum":10000,"maximum":10000000},
        "points":{"type":"array","minItems":2,"maxItems":256,"items":{"type":"array","minItems":2,"maxItems":2,"items":int}},
        "vias":{"type":"array","maxItems":255,"items":{"type":"object","additionalProperties":false,
            "required":["point","size_nm","drill_nm"],"properties":{
                "point":{"type":"integer","minimum":1,"maximum":255},
                "to":copper_layer,
                "size_nm":{"type":"integer","minimum":10001,"maximum":10000000},
                "drill_nm":{"type":"integer","minimum":10000,"maximum":9999999}
            }}}
    }}});
    let nm = |lo: i64| json!({"type":"integer","minimum":lo,"maximum":10000000});
    let zones = json!({"type":"array","maxItems":32,"items":{"type":"object","additionalProperties":false,
    "required":["net","layer","clearance_nm"],"properties":{
        "net":string,"layer":copper_layer,
        "outline":{"type":"array","minItems":3,"maxItems":256,"items":{"type":"array","minItems":2,"maxItems":2,"items":int}},
        "clearance_nm":nm(0),"min_thickness_nm":nm(10000),
        "pad_connection":{"type":"string","enum":["thermal","solid","none"]},
        "thermal_gap_nm":nm(0),"thermal_bridge_nm":nm(10000),
        "priority":{"type":"integer","minimum":0,"maximum":100},
        "islands":{"type":"string","enum":["remove"]},
        "name":{"type":"string","maxLength":64}
    }}});
    let points = json!({"type":"array","minItems":2,"maxItems":2,"items":int});
    let copper = json!({"type":"object","additionalProperties":false,"properties":{
        "remove":{"type":"array","items":string},
        "tracks":{"type":"array","items":{"type":"object","additionalProperties":false,"properties":{
            "id":string,"net":string,"layer":string,"width_nm":nm(10000),
            "points":{"type":"array","minItems":2,"maxItems":2,"items":points}}}},
        "vias":{"type":"array","items":{"type":"object","additionalProperties":false,"properties":{
            "id":string,"net":string,"xy_nm":points,"size_nm":nm(10001),"drill_nm":nm(10000)}}}
    }});
    let mut attributes = json!({});
    for name in circuitforge_core::board::value::FIELDS {
        attributes[name] = string.clone();
    }
    let mut symbol_fields = json!({"properties":{"type":"object","properties":attributes,"additionalProperties":false}});
    for name in ["Manufacturer", "MPN", "Voltage", "Tolerance", "Dielectric"] {
        symbol_fields[name] = string.clone();
    }
    let sheets = json!({"type":"array","items":{"type":"object","required":["file"],"properties":{"file":string,"symbols":{"type":"array","items":{"type":"object","properties":symbol_fields}}}}});
    let mut tools = vec![];
    for (name, desc, props, required) in [
        (
            "cf_inspect",
            "Read the saved KiCad project. Start with summary for the revision. validation runs saved board DRC and advisory electrical review with xy_nm locations. sheet: one schematic (filter = file name, default root) with symbols, absolute pin xy_nm, wires and junctions. library: source builtin (default), project or kicad. Search filter, kind and pin_count, follow next as offset. Batch up to 32 filters or exact ids in arrays (ordered results). Compact by default. Use full:true for pins_by_angle with exact IDs. item footprint lists installed names. Use item packages with symbol library:name for verified pin maps, body_mm and pitch_mm. KiCad footprints are unverified. Project source lists symbols on the sheets and in the project's own libraries (sym-lib-table and fp-lib-table entries with a ${KIPRJMOD}/ path). Those can be placed like KiCad parts. For a part KiCad lacks, make the symbol from its datasheet, save the files in the project folder, add the table rows and inspect again. board: footprints with absolute pad xy_nm and nets, tracks and vias with ids. footprints: paged, filter by reference, UUID or net. connectivity: KiCad-resolved nets (filter by net or reference). erc: schematic findings. image: picture of the saved board with copper at its real size. Whole board by default, or a close-up of a part, UUID or net (filter) or region_nm [x0,y0,x1,y1]. layer shows one copper layer. review: final check of a routed board. Pass currents_a {net: continuous A} and power_w {reference: W turned into heat} from datasheets or your own calculation, 0 for negligible. They are kept for this project and used in every later draft check. Returns status (fix, clear or stop), a todo list with ready copper edits, track and via current estimates (IPC-2221), heat estimates, loads that are still unknown, and pictures with numbered marks. temp_rise_c is the allowed track warming, default 10. restart:true starts counting fix rounds again when the user asks for new work.",
            json!({"query":{"type":"string","enum":["summary","footprints","rules","nets","schematics","sheet","library","board","connectivity","erc","validation","image","review"]},"region_nm":{"type":"array","items":int,"minItems":4,"maxItems":4},"layer":string,"currents_a":{"type":"object","additionalProperties":{"type":"number","minimum":0,"maximum":100}},"power_w":{"type":"object","additionalProperties":{"type":"number","minimum":0,"maximum":100}},"temp_rise_c":{"type":"integer","minimum":1,"maximum":100},"restart":{"type":"boolean"},"filter":string,"offset":int,"source":{"type":"string","enum":["builtin","kicad","project"]},"symbol":string,"item":{"type":"string","enum":["symbol","footprint","packages"]},"kind":string,"pin_count":int,"full":{"type":"boolean"},"filters":{"type":"array","items":string,"maxItems":32},"ids":{"type":"array","items":string,"maxItems":32}}),
            vec![],
        ),
        (
            "cf_draft",
            "Use board:{} to fit a single rectangular outline around placed courtyards (default with layout, margin_nm 3000000, grid_nm 100000, aligned connector sides retained). Or board:{width_nm,height_nm,origin?:[x,y],corner_radius_nm?}, or board:{diameter_nm,origin?} for a round board. Omit zone outline for an inset rectangular pour, split nets use pad bounds and star resistor pads. Correct a blocked draft with amend:{transaction, drop?:{routes:[2],zones:[0]}}: it starts from that draft, removes the items at these zero-based positions and adds or replaces what this call holds (placements by reference, moves by id, symbols by reference). Optional fab_profile (generic_2layer to generic_8layer, or one from the user's profile file) applies rule minimums and a proposed finish. May be staged alone. Read validation.fab_profile, advisories and zones. Manufacturer, MPN, Voltage, Tolerance and Dielectric are strings directly on each symbol or in properties. For a placed board with 2, 4, 6 or 8 copper layers and any closed Edge.Cuts outline (lines, arcs, circles, polygons; inner loops are cutouts), pass autoroute:{passes?:1-100,timeout_s?:1-600,width_nm?:integer (Default class only),copper_layers?:2|4|6|8 (expand implicit two-layer boards only),constraints?:{pairs:[{positive:[from,to],negative:[from,to],layer,gap_nm,max_skew_nm,target_nm?}],lengths:[{net,target_nm,tolerance_nm}],planes:[{net,layer,region?:[[x,y],...]}] (dedicated plane layer: the net is fanned out to through vias and a zone is added; regions split one layer between nets),auto_planes?:boolean (ground and the busiest supply on free inner layers)},shove?:{route:{net,layer,width_nm,points,vias?},rounds?:0-4} (interactive shove: commit this track, rip other-net copper it violates and reroute it around, cascading outward; pads and edges are never moved)} instead of routes. Net classes, widths, clearances and via sizes come from the project net_settings (classes, netclass_patterns, netclass_assignments). All existing tracks, arcs and vias are preserved on or off the 50 micrometre grid at any angle; copper graphics are obstacles. Apply length and pair constraints only to untouched nets. May be used with layout and placements. Use Ref.Pad endpoints for pairs on a shared back or inner trunk with front breakouts. Lengths are planar nm excluding via barrels. Single-ended tuning requires two pads. Runs natively in Rust. Review validation.autoroute and unrouted. Stage a checked edit of the saved project as one transaction, then run KiCad DRC (and ERC for sheet edits) against the original. New or changed errors are listed in errors. They do not stop a commit, so work is never lost, but the board cannot be manufactured until they are fixed. All coordinates are integer nanometres, y down. Fields: revision (from inspect); sync_pcb (optional boolean, stage linked PCB changes with sheet edits and review validation.pcb_diff and unrouted; do not combine with other board edits); sheets: [{file, symbols:[{id:null for new or UUID, lib, reference, footprint?:verified library:name from cf_inspect library item packages, symbol_unit?:1-based unit number, alternates?:map from pin number to function name, value (engineering text, e.g. 4k7 or 100nF) OR value_si (number) with unit (ohm/F/H/Hz/A/V), properties?:{Voltage,Tolerance,Dielectric,Power,Current,Temperature,Manufacturer,MPN,Datasheet} (optional strings, e.g. 5V, 1%, X7R, 250mW, 1A, -40..85), xy:[x,y], angle:0|90|180|270}], wires:[[[x1,y1],[x2,y2]]], remove:[UUIDs of symbols, wires or junctions], junctions:[[x,y]], paths:[[[x,y],...]] (polylines; CircuitForge splits wires where an end lands mid-wire and adds junctions where three or more ends meet), connect:[{from:'R1.2', to:'D1.A', via?:[[x,y],...]}] (pin by number or name, resolved after this edit's symbols are placed; without via the wire runs horizontally then vertically, pins it would cross are refused)}] (every sheet field except file may be omitted); moves: [{revision, id, x_nm, y_nm, turns, flip?:true to put the part on the other side, tracks?:'follow'|'keep' (default follow: connected tracks and vias come along)}]; routes: [{net, layer (any copper layer the board has), width_nm, points:[[x,y],...], vias?:[{point,size_nm,drill_nm,to?:layer}]}]; copper: {remove?:[UUIDs of saved tracks or vias], tracks?:[{id, points?, width_nm?} to reshape a saved straight track, or {net, layer, width_nm, points:[[x,y],[x,y]]} to add one], vias?:[{id, xy_nm?, size_nm?, drill_nm?} to change a saved via, or {net, xy_nm, size_nm, drill_nm} to add one]} (IDs from cf_inspect board; applied before routes, so rip up and reroute in one draft; locked and grouped copper is refused; a removal that leaves a net open is listed as an error); zones: [{net (named, e.g. GND), layer, outline:[[x,y],... closed simple polygon, 3-256 points], clearance_nm (KiCad uses the larger of this and the net class rule), min_thickness_nm?=250000, pad_connection?:'thermal'|'solid'|'none', thermal_gap_nm?=500000, thermal_bridge_nm?=500000, priority?=0, islands?:'remove', name?}]. KiCad refills every zone on the candidate, the stored fill is KiCad's result, and validation.zones reports per-zone fill regions, islands and area; empty or isolated fill and new copper_edge_clearance findings count as errors. Overlapping silkscreen is reported in silk_findings and does not block. Different-net zones overlapping on one layer need different priorities. A through via continues the track on layer to at a zero-based point after the first, in strictly increasing order. Without to it switches between F.Cu and B.Cu. On the last point the track ends in the via, e.g. to reach a plane. Drill must be smaller than diameter. Inspect validation.transitions and advisory validation.route_feedback. layout: digest from cf_layout. Repeat its placements, not_placed list and board size with layout. The stated outline is remembered in the project: another shape or size is blocked until the user agrees and accept has outline_changed. A new layout may be committed with open connections (validation.routing: not routed) and routed later. Place new symbols on the root sheet or a direct child sheet on a 1270000 nm grid. Prefer connect or paths over raw wires: raw wires join only at endpoints or pins, so a raw branch must end on a wire end, with the wire split and a junction added where three or more ends meet. Crossing wires never connect. paths and connect refuse a wire that passes over any pin; end it on the pin or add via points. Raw wires are not checked. labels: [{pin:'U1.4', text:'SDA'}] places a local net label on a pin end; pins with the same text join one net, so no wire has to cross the sheet. no_connect: ['U1.5'] flags an intentionally unused pin for ERC; a wire may not end there. A power symbol joins a rail when placed with its pin on the target pin end. Commit with cf_transaction. Inspect again for the current revision.",
            json!({"revision":string,"board":{"type":"object","additionalProperties":false,"properties":{"width_nm":int,"height_nm":int,"corner_radius_nm":int,"diameter_nm":int,"margin_nm":int,"grid_nm":int,"origin":{"type":"array","items":int,"minItems":2,"maxItems":2}}},"autoroute":{"type":"object","additionalProperties":false,"properties":{"passes":{"type":"integer","minimum":1,"maximum":100},"timeout_s":{"type":"integer","minimum":1,"maximum":600},"width_nm":{"type":"integer"},"copper_layers":{"type":"integer","enum":[2,4,6,8]},"constraints":{"type":"object","additionalProperties":false,"properties":{"pairs":{"type":"array"},"lengths":{"type":"array"},"planes":{"type":"array"},"auto_planes":{"type":"boolean"}}},"shove":{"type":"object"}}},"sync_pcb":{"type":"boolean"},"sheets":sheets,"fab_profile":{"type":"string","enum":profiles},"amend":{"type":"object","additionalProperties":false,"required":["transaction"],"properties":{"transaction":string,"drop":{"type":"object","additionalProperties":{"type":"array","items":int}}}},"moves":{"type":"array"},"routes":routes,"copper":copper,"zones":zones,"layout":string,"placements":placements,"not_placed":{"type":"array","items":string},"accept":{"type":"array","items":{"type":"string","enum":["outline_changed"]}}}),
            vec!["revision"],
        ),
        (
            "cf_layout",
            "Place the parts of the saved schematic on the board (1-200 connected parts with verified packages, multi-unit parts and child sheets included). The board may be the empty New Project template, any empty board with its own outline, which is kept, or a board that already has parts. There the missing parts are added inside the outline, clear of the saved ones, and everything saved stays in place: give placements for new parts only. not_placed in the result lists parts without a free place. They are left out, never put off the board. Pass not_placed to leave parts for later. Pass currents_a {net: continuous A} to get power_nets: the track width for each power net, and which nets still need a current. Connected parts are grouped by default. Override unique references with front footprint origins on a 5000 nm grid, rotation in degrees counterclockwise. On commit the outline fits the placed courtyards. In a new project plan placements inside x=60..160, y=60..130 mm (x=10..110, y=10..80 in projects from 0.4.8 and older), or pass board {width_nm,height_nm} for another area with the same top left corner, or {diameter_nm} for a round one. The sheet follows the board, so it stays in the middle. Pass the same board to cf_draft. All overlaps are reported at once with the distance to move. spread:true moves overlapping parts apart and returns the placements to use. PCB Edge markers align automatically, on a round board too. A stated position for such a connector must be on the edge its marker points to: a refusal names one that works, and spread:true moves it there. For unmarked footprints set edge (left/right/top/bottom) and a pose touching or crossing just that side. Review edges[].overhang_nm and DRC. Unlisted parts stay fixed. Returns KiCad library footprints with absolute pad positions, a placement diagram and a digest. Pass the same placements and the digest as layout to cf_draft, optionally with routes, to stage it. The draft result's validation.unrouted counts connections still without copper; 0 means fully routed.",
            json!({"revision":string,"placements":placements,"not_placed":{"type":"array","items":string},"currents_a":currents,"temp_rise_c":{"type":"integer","minimum":1,"maximum":100},"spread":{"type":"boolean"},"board":{"type":"object","additionalProperties":false,"properties":{"width_nm":int,"height_nm":int,"diameter_nm":int}}}),
            vec!["revision"],
        ),
        (
            "cf_open",
            "Omit arguments or use mode active to inspect the current project. A path may only open a forward export of the bound project or the current live output. In live mode the GUI selection takes precedence on the next call.",
            json!({"path":string,"mode":{"type":"string","enum":["active"]}}),
            vec![],
        ),
        (
            "cf_manufacture",
            "Create a separate local ZIP of Gerbers, drills, BOM, positions and evidence from the saved project, also one finished in KiCad. Requires clean DRC, connected fills, no unrouted connections and clean schematic checks. Distant decoupling, missing courtyards, an oversized outline and overlapping silkscreen are matters of judgement: the call answers needs_acceptance with the findings and makes no files. Show them to the user, and call again with accept listing the kinds the user agreed to. They are recorded in Review.json. outputs adds pdf, step, ipc2581 or odb. Review output before fabrication.",
            json!({"revision":string,"accept":{"type":"array","items":string},"outputs":{"type":"array","items":{"type":"string","enum":["pdf","step","ipc2581","odb"]}}}),
            vec!["revision"],
        ),
        (
            "cf_preview",
            "Stage one front or back footprint at absolute nanometres with optional counterclockwise quarter turns and flip to the other side and run KiCad baseline and candidate DRC.",
            json!({"revision":string,"id":string,"x_nm":int,"y_nm":int,"turns":{"type":"integer","enum":[0,1,2,3]},"flip":{"type":"boolean"},"tracks":{"type":"string","enum":["follow","keep"]}}),
            vec!["revision", "id", "x_nm", "y_nm"],
        ),
        (
            "cf_validate",
            "Read recorded validation for an immutable preview.",
            json!({"transaction":string}),
            vec!["transaction"],
        ),
        (
            "cf_transaction",
            "Commit or undo in place with reviewed digest in live mode. Explicit board CLI sessions export a copy. Also abort or get status.",
            json!({"action":{"type":"string","enum":["commit","undo","status","abort"]},"digest":string,"transaction":string}),
            vec!["transaction", "action"],
        ),
    ] {
        tools.push(json!({"name":name,"description":desc,"inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false}}))
    }
    json!({"tools":tools})
}
fn rpc(project: &mut Option<Project>, v: Value, switched: bool) -> Value {
    let id = &v["id"];
    let result = match v["method"].as_str().unwrap_or("") {
        "initialize" => {
            json!({"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"circuitforge","version":env!("CARGO_PKG_VERSION")},"instructions":INSTRUCTIONS})
        }
        "ping" => json!({}),
        "tools/list" => schema(),
        "tools/call" => {
            let Some(p) = project.as_mut() else {
                let msg = crate::active::MISSING;
                return json!({"jsonrpc":"2.0","id":id,"result":{"content":[{"type":"text","text":msg}],"structuredContent":{"error":msg},"isError":true}});
            };
            let params = &v["params"];
            let name = params["name"]
                .as_str()
                .and_then(|n| n.strip_prefix("cf_"))
                .unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            let mut images = vec![];
            let query = arguments["query"].as_str().unwrap_or_default().to_owned();
            let mut frame_id = None;
            if matches!(name, "draft" | "layout") {
                p.record(json!({"tool":"progress","operation":name}));
            }
            let mut data = if name == "open" {
                open(p, arguments.clone())
            } else {
                validate_args(name, &arguments).and_then(|_| {
                    dispatch(p, name, arguments.clone(), |rev, frame| {
                        // A review returns several views. A draft shows its latest state.
                        if name != "inspect" {
                            images.clear();
                        }
                        images.extend(crate::diagram::render(frame));
                        if name == "inspect" {
                            return;
                        }
                        frame_id = p.cache_frame(rev, frame).ok();
                        if name == "draft" {
                            p.record(json!({"tool":"checking","frame":frame_id,"pcb":frame["pads"].is_object()}));
                        }
                    })
                })
            }
            .unwrap_or_else(|e| {
                let mut v = json!({"error":format!("{e:#}")});
                if v["error"].as_str().is_some_and(|e| e.contains(crate::project::CHANGED)) {
                    v["next_step"] = json!("Call cf_inspect summary and use the new revision.");
                }
                v
            });
            if name == "inspect" && query == "image" && images.is_empty() && data["error"].is_null()
            {
                data = json!({"error":"This board cannot be drawn. It needs an Edge.Cuts outline, at most 512 parts and 5000 tracks."});
            }
            // Live feed for a workspace following this project (display only).
            if !name.is_empty() {
                let mut event = crate::project::summarize(name, &arguments, &data);
                if name == "layout" {
                    event["frame"] = json!(frame_id);
                }
                p.record(event);
            }
            if data.is_object() {
                data["project_path"] = json!(p.path());
                if switched {
                    data["project_changed"] = json!(true);
                }
            }
            let mut content = vec![];
            if data.get("error").is_some() {
                images.clear();
            }
            if !images.is_empty() {
                data["diagram"] = json!(
                    "Top view with copper at its real size. Red F.Cu, blue B.Cu, yellow pads (white outline for pad 1), white vias. Shaded areas are KiCad's computed zone fill (orange = kept island), dashed outlines are zone boundaries. Dotted lines show net membership before routing. Use exact pad coordinates and DRC for decisions."
                );
            }
            content.push(json!({"type":"text","text":data.to_string()}));
            for png in images {
                content.push(json!({"type":"image","mimeType":"image/png","data":png}));
            }
            json!({"content":content,"structuredContent":data,"isError":data.get("error").is_some()||data["validation"]["can_save"]==false})
        }
        _ => {
            return json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}});
        }
    };
    json!({"jsonrpc":"2.0","id":id,"result":result})
}
fn open(p: &mut Project, args: Value) -> Result<Value> {
    if args == json!({})
        || args == json!({"mode":"active"})
        || (p.is_live()
            && args.as_object().is_some_and(|a| a.len() == 1)
            && args["path"]
                .as_str()
                .and_then(|s| Project::new(s).ok())
                .is_some_and(|n| n.path() == p.path()))
    {
        return call(p, "inspect", json!({"query":"summary"}));
    }
    ensure!(
        args.as_object().is_some_and(|o| o.len() == 1),
        "expected only path"
    );
    let next = p.open_export(args["path"].as_str().context("missing path")?)?;
    let summary = call(&next, "inspect", json!({"query":"summary"}))?;
    *p = if p.is_live() { next.live()? } else { next };
    Ok(summary)
}
pub fn serve(mut p: Option<Project>) -> Result<()> {
    let live = p.is_none();
    if live {
        p = crate::active::current().ok()
    }

    for line in io::stdin().lock().lines() {
        match serde_json::from_str::<Value>(&line?) {
            Ok(v) if v.get("id").is_some() => {
                let mut switched = false;
                if live && v["method"] == "tools/call" {
                    let next = crate::active::current().ok();
                    let path = next.as_ref().map(Project::path);
                    if path != p.as_ref().map(Project::path) {
                        switched = path.is_some();

                        p = next;
                    }
                }
                println!("{}", rpc(&mut p, v, switched))
            }
            Ok(_) => (),
            Err(_) => println!(
                "{}",
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}})
            ),
        }
    }
    Ok(())
}

pub fn checked_call(p: &Project, name: &str, args: Value) -> Result<Value> {
    validate_args(name, &args)?;
    call(p, name, args)
}
fn validate_args(name: &str, args: &Value) -> Result<()> {
    let list = schema();
    let tools = list["tools"].as_array().unwrap();
    let spec = &tools
        .iter()
        .find(|s| s["name"] == format!("cf_{name}"))
        .context("unknown tool")?["inputSchema"];
    let fields = args
        .as_object()
        .context(r#"expected arguments object, example {"revision":"<cf_inspect revision>"}"#)?;
    for key in spec["required"].as_array().unwrap() {
        if !fields.contains_key(key.as_str().unwrap()) {
            return Err(shape(key.as_str().unwrap()));
        }
    }
    for (key, value) in fields {
        let ty = &spec["properties"][key];
        let valid = match ty["type"].as_str() {
            Some("string") => value.is_string(),
            Some("integer") => value.is_i64(),
            Some("object") => value.is_object(),
            Some("array") => value.is_array(),
            Some("boolean") => value.is_boolean(),
            _ => false,
        };
        if !valid {
            return Err(shape(key));
        }
        if let Some(opts) = ty["enum"].as_array() {
            ensure!(opts.contains(value), "unsupported {key}")
        }
    }
    if let Some(offset) = fields.get("offset") {
        ensure!(offset.is_u64(), "invalid offset")
    }
    Ok(())
}
