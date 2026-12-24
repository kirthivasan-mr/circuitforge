use super::*;
use std::collections::BTreeSet;

pub(super) const NOTICE: &str = "ERC and DRC do not establish electrical correctness or manufacturability. Review return paths, ratings, packages and fabrication constraints.";
pub(super) const COURTYARDS: [&str; 3] = [
    "missing_courtyard",
    "malformed_courtyard",
    "courtyards_overlap",
];

#[derive(Clone, Copy, Serialize, Deserialize, Debug)]
pub enum Profile {
    #[serde(rename = "generic_2layer")]
    Two,
    #[serde(rename = "generic_4layer")]
    Four,
}
impl Profile {
    pub fn layers(self) -> usize {
        match self {
            Self::Two => 2,
            Self::Four => 4,
        }
    }
    fn minima(self) -> [(&'static str, f64); 6] {
        let track = match self {
            Self::Two => 0.20,
            Self::Four => 0.15,
        };
        [
            ("min_track_width", track),
            ("min_clearance", track),
            ("min_through_hole_diameter", 0.30),
            ("min_via_annular_width", 0.15),
            ("min_via_diameter", 0.60),
            ("solder_mask_min_width", 0.10),
        ]
    }
    fn finish(self) -> &'static str {
        match self {
            Self::Two => "Lead free HASL",
            Self::Four => "ENIG",
        }
    }
}
fn object(v: &mut Value) -> Result<&mut Value> {
    if v.is_null() {
        *v = json!({})
    }
    ensure!(v.is_object(), "invalid project design settings");
    Ok(v)
}
pub(super) fn courtyard_rules(settings: &mut Value) -> Result<()> {
    let board = object(&mut settings["board"])?;
    let design = object(&mut board["design_settings"])?;
    let checks = object(&mut design["rule_severities"])?;
    for key in COURTYARDS {
        checks[key] = json!("error")
    }
    Ok(())
}
pub(super) fn configure(file: &Path, profile: Option<Profile>, placed: bool) -> Result<Value> {
    let mut settings: Value = serde_json::from_slice(&fs::read(file)?)?;
    ensure!(settings.is_object(), "invalid project file");
    if placed {
        courtyard_rules(&mut settings)?
    }
    if let Some(p) = profile {
        let board = object(&mut settings["board"])?;
        let design = object(&mut board["design_settings"])?;
        let rules = object(&mut design["rules"])?;
        for (key, min) in p.minima() {
            let existing = if rules[key].is_null() {
                0.
            } else {
                rules[key].as_f64().context("non-numeric board minimum")?
            };
            rules[key] = json!(min.max(existing));
        }
        settings["circuitforge_fab_profile"] = json!(p);
        settings["circuitforge_surface_finish"] = json!(p.finish());
    }
    if placed || profile.is_some() {
        fs::write(file, serde_json::to_vec_pretty(&settings)?)?
    }
    Ok(settings)
}
pub(super) fn active(settings: &Value, board: &Value) -> Result<Value> {
    let Some(id) = settings.get("circuitforge_fab_profile") else {
        return Ok(Value::Null);
    };
    let profile: Profile = serde_json::from_value(id.clone())?;
    ensure!(
        settings["circuitforge_surface_finish"] == profile.finish(),
        "stored profile finish mismatch"
    );
    let count = board["layers"]
        .as_array()
        .context("missing board layers")?
        .iter()
        .filter(|l| l.as_str().is_some_and(|l| l.ends_with(".Cu")))
        .count();
    ensure!(
        count == profile.layers(),
        "fabrication profile requires {} copper layers, found {count}. Select a matching profile.",
        profile.layers()
    );
    let mut effective = json!({});
    for (key, min) in profile.minima() {
        let val = &settings["board"]["design_settings"]["rules"][key];
        ensure!(
            val.as_f64().is_some_and(|x| x >= min),
            "profile minimum not met for {key}"
        );
        effective[key] = val.clone();
    }
    Ok(json!({"id":id,"copper_layers":count,"finish":profile.finish(),"rules_mm":effective}))
}
pub(super) fn job(bytes: &[u8], profile: &Value) -> Result<Vec<u8>> {
    let mut job: Value = serde_json::from_slice(bytes)?;
    let specs = &mut job["GeneralSpecs"];
    ensure!(
        specs["LayerNumber"] == profile["copper_layers"],
        "Gerber job layer count disagrees with fabrication profile"
    );
    ensure!(
        matches!(
            specs["Finish"].as_str(),
            None | Some("" | "None" | "Unspecified")
        ) || specs["Finish"] == profile["finish"],
        "existing board finish conflicts with fabrication profile"
    );
    specs["Finish"] = profile["finish"].clone();
    // Keep KiCad's measured DesignRules; the extension holds requested minimums.
    job["CircuitForgeFabricationProfile"] = profile.clone();
    Ok(serde_json::to_vec_pretty(&job)?)
}

// BOM rows may include commas, doubled quotes and line breaks inside fields.
pub(super) fn bom_warnings(csv: &str) -> Result<Vec<Value>> {
    let mut rows = vec![];
    let mut row = vec![];
    let mut text = String::new();
    let mut quoted = false;
    let mut chars = csv
        .trim_start_matches('\u{feff}')
        .chars()
        .chain(['\n'])
        .peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                text.push('"')
            }
            '"' => quoted = !quoted,
            ',' | '\n' if !quoted => {
                row.push(std::mem::take(&mut text));
                if c == '\n' {
                    if row.len() > 1 {
                        rows.push(std::mem::take(&mut row))
                    } else {
                        row.clear()
                    }
                }
            }
            '\r' if !quoted => {}
            _ => text.push(c),
        }
    }
    ensure!(!quoted && rows.len() > 1, "invalid or empty BOM");
    let header = &rows[0];
    let column = |name: &str| {
        header
            .iter()
            .position(|c| c == name)
            .with_context(|| format!("missing BOM field {name}"))
    };
    let (refs, mpn, voltage, footprint) = (
        column("Refs")?,
        column("MPN")?,
        column("Voltage")?,
        column("Footprint")?,
    );
    let mut out = vec![];
    for row in rows.iter().skip(1) {
        ensure!(row.len() == header.len(), "malformed BOM row");
        let r = &row[refs];
        let missing = |i: usize| matches!(row[i].trim(), "" | "~" | "-");
        if missing(mpn) {
            out.push(json!({"kind":"missing_mpn","reference":r,"message":format!("{r} has no manufacturer part number.")}))
        }
        if missing(voltage)
            && (r
                .strip_prefix('C')
                .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
                || row[footprint].starts_with("Capacitor"))
        {
            out.push(json!({"kind":"missing_voltage","reference":r,"message":format!("{r} has no capacitor voltage rating.")}))
        }
    }
    Ok(out)
}

/// Add current and heat findings to the advisories, and what they are based on.
pub(super) fn review_loads(text: &str, validation: &mut Value, loads: &board::Loads) -> Result<()> {
    let mut report = board::load_review(text, loads)?;
    if let (Some(all), Some(new)) = (
        validation["advisories"].as_array_mut(),
        report["findings"].as_array_mut(),
    ) {
        all.append(new);
    }
    report.as_object_mut().unwrap().remove("findings");
    validation["loads"] = report;
    Ok(())
}

/// `before` is the original board's report when checking an edit. Silkscreen and
/// edge findings it already had stay visible as warnings, so an existing board can
/// be fixed step by step. Without it (saved board, manufacturing) all of them block.
pub(super) fn review(
    text: &str,
    validation: &mut Value,
    before: Option<&Value>,
    report: &Value,
    settings: &Value,
    model: &Value,
    refilled: bool,
) -> Result<()> {
    validation["review_note"] = json!(NOTICE);
    validation["advisories"] = json!(board::electrical_review(text)?);
    validation["fab_profile"] = active(settings, model)?;
    let key = |v: &Value| {
        let mut v = v.clone();
        if let Some(items) = v["items"].as_array_mut() {
            items.sort_by_cached_key(|i| i.to_string());
        }
        v.to_string()
    };
    let known: BTreeSet<String> = before
        .and_then(|b| b["violations"].as_array())
        .into_iter()
        .flatten()
        .filter(|v| v["type"] != "isolated_copper")
        .map(key)
        .collect();
    let critical: Vec<_> = report["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| {
            matches!(
                v["type"].as_str(),
                Some("isolated_copper" | "silk_overlap" | "copper_edge_clearance")
            ) && !known.contains(&key(v))
        })
        .collect();
    if !critical.is_empty() {
        validation["allowed"] = json!(false);
    }
    validation["blocking_findings"] = json!(critical);
    let mut issues: Vec<Value> = validation["advisories"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["kind"] == "distant_decoupling")
        .cloned()
        .collect();
    if model["footprints"]
        .as_array()
        .is_some_and(|v| !v.is_empty())
    {
        match board::size_review(text, model) {
            Ok(v) => {
                if v["oversized"] == true {
                    issues.push(json!({"kind":"oversized_outline","geometry":v}));
                }
                validation["geometry"] = v;
            }
            Err(e) => issues.push(json!({"kind":"courtyard_or_outline","error":format!("{e:#}")})),
        }
    }
    validation["manufacturing_issues"] = json!(issues);
    if model["zones"].as_u64().unwrap_or(0) == 0 {
        return Ok(());
    }
    let mut zones = zone_report(text)?;
    zones["refilled"] = json!(refilled);
    let mut blocked = BTreeSet::new();
    for warning in zones["warnings"].as_array().unwrap() {
        if matches!(
            warning["kind"].as_str(),
            Some("empty_fill" | "islands_kept" | "unconnected_fill")
        ) {
            blocked.insert(warning["zone"].as_str().unwrap_or_default().to_string());
        }
    }
    for issue in report["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["type"] == "isolated_copper")
    {
        let id = issue["items"][0]["uuid"].as_str().unwrap_or_default();
        blocked.insert(id.to_owned());
    }
    if !blocked.is_empty() {
        validation["allowed"] = json!(false);
        zones["blocked"] = json!(blocked);
        zones["reason"] =
            json!("Empty or isolated copper. Connect the affected region or remove it.");
    }
    zones["zones"].as_array_mut().unwrap().truncate(64);
    validation["zones"] = zones;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignores_quoted_delimiters_in_bom() -> Result<()> {
        let rows = "Refs,MPN,Voltage,Footprint,Manufacturer\r\nC1,\"ABC,123\",16V,Capacitor_SMD:C,\"A \"\"quoted\"\"\nname\"\r\nC2,,,Capacitor_THT:C,ACME\r\nR1,TEST,,R,Test";
        let issues = bom_warnings(rows)?;
        assert_eq!(issues.len(), 2);
        assert!(issues.iter().all(|i| i["reference"] == "C2"));
        assert!(bom_warnings("Refs,MPN,Voltage,Footprint\nC1,\"bad").is_err());
        Ok(())
    }
    #[test]
    fn profile_never_relaxes_existing_rules_or_relabels_a_finish() -> Result<()> {
        let t = tempfile::tempdir()?;
        let path = t.path().join("board.kicad_pro");
        fs::write(
            &path,
            r#"{"board":{"design_settings":{"rules":{"min_track_width":0.35,"min_via_annular_width":0.2}}}}"#,
        )?;
        let s = configure(&path, Some(Profile::Two), true)?;
        let f = active(&s, &json!({"layers":["F.Cu","B.Cu"]}))?;
        assert_eq!(f["rules_mm"]["min_track_width"], 0.35);
        assert_eq!(f["rules_mm"]["min_via_annular_width"], 0.2);
        assert!(job(br#"{"GeneralSpecs":{"LayerNumber":2,"Finish":"ENIG"}}"#, &f).is_err());
        assert!(job(br#"{"GeneralSpecs":{"LayerNumber":4,"Finish":"None"}}"#, &f).is_err());
        Ok(())
    }
    #[test]
    fn critical_warnings_block_and_preserve_coordinates() -> Result<()> {
        for kind in [
            "silk_overlap",
            "copper_edge_clearance",
            "silk_edge_clearance",
        ] {
            let mut v = json!({"allowed":true});
            let report = json!({"violations":[{"severity":"warning","type":kind,"items":[{"pos":{"x":4,"y":7}}]}]});
            review(
                "(kicad_pcb)",
                &mut v,
                None,
                &report,
                &json!({}),
                &json!({}),
                false,
            )?;
            if kind == "silk_edge_clearance" {
                assert_eq!(v["allowed"], true)
            } else {
                assert_eq!(v["allowed"], false);
                assert_eq!(
                    v["blocking_findings"][0]["items"][0]["pos"],
                    json!({"x":4,"y":7})
                );
            }
        }
        Ok(())
    }
    #[test]
    fn an_edit_is_blocked_only_by_new_silkscreen_or_edge_findings() -> Result<()> {
        let finding = |a: &str, b: &str| json!({"severity":"warning","type":"silk_overlap","items":[{"uuid":a},{"uuid":b}]});
        let old = json!({"violations":[finding("C2", "C3")]});
        let check = |before: Option<&Value>, report: Value| -> Result<Value> {
            let mut v = json!({"allowed":true});
            review(
                "(kicad_pcb)",
                &mut v,
                before,
                &report,
                &json!({}),
                &json!({}),
                false,
            )?;
            Ok(v)
        };
        // Already there, even with its items listed the other way round.
        let same = json!({"violations":[finding("C3", "C2")]});
        assert_eq!(check(Some(&old), same.clone())?["allowed"], true);
        // The saved-board and manufacturing checks still refuse it.
        assert_eq!(check(None, same)?["allowed"], false);
        let more = json!({"violations":[finding("C2", "C3"), finding("C2", "R1")]});
        let v = check(Some(&old), more)?;
        assert_eq!(v["allowed"], false);
        assert_eq!(v["blocking_findings"], json!([finding("C2", "R1")]));
        Ok(())
    }
    #[test]
    fn disconnected_region_blocks_with_position() -> Result<()> {
        let mut v = json!({"allowed":true});
        review(
            r#"(kicad_pcb(zone(net "GND")(uuid z)(layer "B.Cu")(filled_polygon(layer "B.Cu")(pts(xy 3 4)(xy 6 5)(xy 4 6)))))"#,
            &mut v,
            None,
            &json!({"violations":[]}),
            &json!({}),
            &json!({"zones":1}),
            true,
        )?;
        assert_eq!(v["allowed"], false);
        assert_eq!(
            v["zones"]["warnings"][0]["regions"][0]["xy_mm"],
            json!([3., 4.])
        );
        Ok(())
    }
    #[test]
    fn isolated_warning_always_blocks() -> Result<()> {
        let issue =
            json!({"type":"isolated_copper","severity":"warning","items":[{"uuid":"zone1"}]});
        let report = json!({"$schema":"https://schemas.kicad.org/drc.v1.json","kicad_version":"10.0.8","included_severities":["error","warning"],"coordinate_units":"mm","ignored_checks":[],"source":"t.kicad_pcb","violations":[issue,issue,issue],"unconnected_items":[],"schematic_parity":[]});
        let v = policy::compare(&report, &report)?;
        assert_eq!(v["findings"].as_array().unwrap().len(), 1);
        assert_eq!(v["candidate_warnings_or_exclusions"], 1);
        for mode in [0, 1] {
            let text = format!(
                "(kicad_pcb (zone(net \"GND\")(uuid zone1)(layer \"F.Cu\")(fill yes (island_removal_mode {mode}))))"
            );
            let mut check = v.clone();
            review(
                &text,
                &mut check,
                Some(&report),
                &report,
                &json!({}),
                &json!({"zones":1}),
                true,
            )?;
            assert_eq!(check["allowed"], false);
        }
        Ok(())
    }
}
