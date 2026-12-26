use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
// KiCad may reverse the two participants of a symmetric error. All other
// fields (including descriptions, locations and numeric evidence) must match.
fn canonical(v: &Value) -> Value {
    let mut out = v.clone();
    if matches!(
        out["type"].as_str(),
        Some("clearance" | "unconnected_items" | "shorting_items")
    ) && let Some(a) = out["items"].as_array_mut()
        && a.len() == 2
        && a.iter()
            .all(|i| i["uuid"].as_str().is_some_and(|s| !s.is_empty()))
    {
        a.sort_by_cached_key(|i| i.to_string())
    }
    out
}
/// Net of an open connection, read from KiCad's "Pad 1 [GND] of R1 on F.Cu".
fn open_net(v: &Value) -> Option<&str> {
    let text = v["items"][0]["description"].as_str()?;
    let start = text.find('[')? + 1;
    let end = [" of ", " on "]
        .iter()
        .filter_map(|k| text.find(&format!("]{k}")))
        .min()
        .or_else(|| text.rfind(']'))?;
    text.get(start..end).filter(|n| !n.is_empty())
}
/// A saved placement is routed step by step, so KiCad names other ends for the
/// connections that are still open. Only a net with more of them than before
/// lost copper. Findings without a readable net stay strict.
fn still_open(v: &Value, a: &Value, b: &Value) -> bool {
    let Some(net) = open_net(v) else { return false };
    let count = |r: &Value| {
        r["unconnected_items"]
            .as_array()
            .map_or(0, |l| l.iter().filter(|v| open_net(v) == Some(net)).count())
    };
    count(b) <= count(a)
}
/// Accept the open connections of a new, unrouted layout. Every other new error
/// still blocks, and manufacturing always requires a routed board.
pub fn allow_unrouted(v: &mut Value) {
    let Some(new) = v["new_or_uncertain"].as_array_mut() else {
        return;
    };
    new.retain(|f| f["type"] != "unconnected_items");
    if new.is_empty() {
        v["allowed"] = json!(true);
    }
    if v["unrouted"].as_u64().unwrap_or(0) > 0 {
        v["routing"] = json!("not routed");
    }
}
/// Accept the open connections of parts that were just added to a board. A
/// connection between two parts that were there before still blocks.
pub fn allow_new_parts(v: &mut Value, added: &[&str]) {
    let Some(new) = v["new_or_uncertain"].as_array_mut() else {
        return;
    };
    let before = new.len();
    new.retain(|f| {
        let on_new = f["items"].as_array().into_iter().flatten().any(|i| {
            i["description"].as_str().is_some_and(|d| {
                added
                    .iter()
                    .any(|r| d.ends_with(&format!(" of {r}")) || d.contains(&format!(" of {r} ")))
            })
        });
        !(f["type"] == "unconnected_items" && on_new)
    });
    if new.len() == before {
        return;
    }
    if new.is_empty() {
        v["allowed"] = json!(true);
    }
    v["routing"] = json!("not routed");
}
pub fn compare(a: &Value, b: &Value) -> Result<Value> {
    compare_reports(a, b, false)
}
pub fn compare_erc(a: &Value, b: &Value) -> Result<Value> {
    let flatten = |v: &Value| -> Result<Value> {
        ensure!(
            v["$schema"] == "https://schemas.kicad.org/erc.v1.json",
            "unsupported ERC"
        );
        let mut out = v.clone();
        let mut findings = vec![];
        let mut paths = vec![];
        for sheet in v["sheets"].as_array().context("missing ERC sheets")? {
            let uid = sheet["uuid_path"].as_str().context("missing sheet path")?;
            paths.push(uid);
            for item in sheet["violations"]
                .as_array()
                .context("missing ERC findings")?
            {
                ensure!(item.is_object(), "malformed ERC");
                let mut finding = item.clone();
                finding["sheet"] = json!(uid);
                findings.push(finding);
            }
        }
        ensure!(!paths.is_empty(), "empty ERC");
        paths.sort();
        out["coverage"] = json!(paths);
        out["violations"] = json!(findings);
        Ok(out)
    };
    let a = flatten(a)?;
    let b = flatten(b)?;
    ensure!(a["coverage"] == b["coverage"], "ERC sheet coverage changed");
    compare_reports(&a, &b, true)
}
fn compare_reports(a: &Value, b: &Value, erc: bool) -> Result<Value> {
    let mut added = vec![];
    let mut remaining = vec![];
    let mut warnings = 0;
    let mut unique_warnings = std::collections::BTreeSet::new();
    let mut baseline = 0;
    for k in [
        "$schema",
        "kicad_version",
        "included_severities",
        "coordinate_units",
        "ignored_checks",
        "source",
    ] {
        ensure!(
            !a[k].is_null() && a[k] == b[k],
            "validation context changed: {k}"
        );
    }
    ensure!(
        (erc || a["$schema"] == "https://schemas.kicad.org/drc.v1.json")
            && a["included_severities"]
                .as_array()
                .context("missing severity")?
                .iter()
                .any(|s| s == "error"),
        "unsupported DRC coverage"
    );
    let lists: &[&str] = if erc {
        &["violations"]
    } else {
        &["violations", "unconnected_items", "schematic_parity"]
    };
    for &k in lists {
        let mut old = vec![];
        for (initial, report) in [(true, a), (false, b)] {
            for v in report[k].as_array().context("incomplete DRC")? {
                ensure!(
                    v["type"].is_string() && v["items"].is_array(),
                    "malformed DRC"
                );
                match v["severity"].as_str() {
                    Some("error") => {
                        if initial {
                            old.push(canonical(v));
                            baseline += 1
                        } else if let Some(i) = {
                            let key = canonical(v);
                            old.iter().position(|x| *x == key)
                        } {
                            remaining.push(v);
                            old.swap_remove(i);
                        } else if k == "unconnected_items" && still_open(v, a, b) {
                            remaining.push(v);
                        } else {
                            added.push(v)
                        }
                    }
                    Some("warning" | "exclusion") => {
                        if !initial && unique_warnings.insert(v.to_string()) {
                            warnings += 1
                        }
                    }
                    _ => anyhow::bail!("unknown severity"),
                }
            }
        }
    }
    let mut displayed = std::collections::BTreeSet::new();
    let findings: Vec<_> = lists
        .iter()
        .flat_map(|k| b[k].as_array().unwrap())
        .filter(|v| displayed.insert(v.to_string()))
        .take(80)
        .collect();
    // Unrouted connections in the candidate, reported explicitly so "routed"
    // is never inferred from an error count.
    // Every error of the candidate, also those that were there before.
    let errors = lists
        .iter()
        .filter(|k| **k != "unconnected_items")
        .flat_map(|k| b[k].as_array().unwrap())
        .filter(|v| v["severity"] == "error")
        .count();
    let unrouted = (!erc).then(|| b["unconnected_items"].as_array().map_or(0, |a| a.len()));
    Ok(
        json!({"unrouted":unrouted,"errors":errors,"findings":findings,"allowed":added.is_empty(),"baseline_errors":baseline,"unchanged_errors":remaining.len(),"candidate_warnings_or_exclusions":warnings,"new_or_uncertain":added,"ignored_checks":b["ignored_checks"],"kicad":b["kicad_version"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn report(open: &[(&str, &str)]) -> Value {
        let items: Vec<_> = open
            .iter()
            .map(|(net, pad)| json!({"type":"unconnected_items","severity":"error","items":[{"uuid":pad,"description":format!("Pad {pad} [{net}] of R1 on F.Cu")}]}))
            .collect();
        json!({"$schema":"https://schemas.kicad.org/drc.v1.json","kicad_version":"10.0.8","source":"t","ignored_checks":[],
            "coordinate_units":"mm","included_severities":["error"],"violations":[],"unconnected_items":items,"schematic_parity":[]})
    }
    #[test]
    fn open_connections_may_change_but_not_grow_per_net() -> Result<()> {
        let saved = report(&[("GND", "1"), ("D[0]", "2")]);
        // Routing one net leaves the other open at a different end.
        let v = compare(&saved, &report(&[("D[0]", "9")]))?;
        assert_eq!((&v["allowed"], &v["unrouted"]), (&json!(true), &json!(1)));
        // The same total does not hide a net that lost copper.
        let v = compare(&saved, &report(&[("GND", "1"), ("GND", "5")]))?;
        assert_eq!(v["allowed"], false);
        Ok(())
    }
    #[test]
    fn only_open_connections_are_accepted_for_a_layout() -> Result<()> {
        let mut after = report(&[("GND", "1")]);
        let mut v = compare(&report(&[]), &after)?;
        assert_eq!(v["allowed"], false);
        allow_unrouted(&mut v);
        assert_eq!(
            (&v["allowed"], &v["routing"]),
            (&json!(true), &json!("not routed"))
        );
        after["violations"] = json!([{"type":"clearance","severity":"error","items":[]}]);
        let mut v = compare(&report(&[]), &after)?;
        allow_unrouted(&mut v);
        assert_eq!(v["allowed"], false);
        assert_eq!(v["new_or_uncertain"].as_array().unwrap().len(), 1);
        Ok(())
    }
    #[test]
    fn only_new_parts_may_stay_open_on_a_saved_board() -> Result<()> {
        // The findings name R1. R10 must not count as R1.
        let after = report(&[("GND", "1")]);
        for (added, allowed) in [(vec!["R1"], true), (vec!["R10", "C1"], false)] {
            let mut v = compare(&report(&[]), &after)?;
            allow_new_parts(&mut v, &added);
            assert_eq!(v["allowed"], allowed);
            assert_eq!(v["routing"] == "not routed", allowed);
        }
        Ok(())
    }
}
