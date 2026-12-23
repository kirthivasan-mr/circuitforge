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
    let unrouted = (!erc).then(|| b["unconnected_items"].as_array().map_or(0, |a| a.len()));
    Ok(
        json!({"unrouted":unrouted,"findings":findings,"allowed":added.is_empty(),"baseline_errors":baseline,"unchanged_errors":remaining.len(),"candidate_warnings_or_exclusions":warnings,"new_or_uncertain":added,"ignored_checks":b["ignored_checks"],"kicad":b["kicad_version"]}),
    )
}
