use super::*;
use std::collections::BTreeSet;

pub(super) const NOTICE: &str = "ERC and DRC do not establish electrical correctness or manufacturability. Review return paths, ratings, packages and fabrication constraints.";
pub(super) const COURTYARDS: [&str; 3] = [
    "missing_courtyard",
    "malformed_courtyard",
    "courtyards_overlap",
];

/// The six board minimums a fabrication profile sets, in mm.
const RULES: [&str; 6] = [
    "min_track_width",
    "min_clearance",
    "min_through_hole_diameter",
    "min_via_annular_width",
    "min_via_diameter",
    "solder_mask_min_width",
];
/// Fabrication limits: the built-in generic ones, or a manufacturer's own from
/// the profile file.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub copper_layers: usize,
    pub finish: String,
    /// Where the numbers come from, such as the manufacturer's page.
    #[serde(default)]
    pub source: String,
    pub rules_mm: std::collections::BTreeMap<String, f64>,
}
impl Profile {
    fn generic(layers: usize) -> Self {
        let (track, finish) = if layers == 2 {
            (0.20, "Lead free HASL")
        } else {
            (0.15, "ENIG")
        };
        Self {
            id: format!("generic_{layers}layer"),
            name: format!("{layers} layers, generic"),
            copper_layers: layers,
            finish: finish.into(),
            source: String::new(),
            rules_mm: RULES
                .into_iter()
                .map(str::to_owned)
                .zip([track, track, 0.30, 0.15, 0.60, 0.10])
                .collect(),
        }
    }
    fn check(&self) -> Result<()> {
        let id = &self.id;
        ensure!(
            !id.is_empty()
                && id.len() <= 64
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b)),
            "profile id {id:?} may use letters, numbers, _ - and . only"
        );
        ensure!(
            matches!(self.copper_layers, 2 | 4 | 6 | 8),
            "profile {id}: copper_layers must be 2, 4, 6 or 8"
        );
        ensure!(!self.finish.is_empty(), "profile {id}: finish is empty");
        for key in RULES {
            ensure!(
                self.rules_mm.get(key).is_some_and(|v| *v > 0. && *v <= 10.),
                "profile {id}: rules_mm.{key} must be above 0 and at most 10 mm"
            );
        }
        ensure!(
            self.rules_mm.len() == RULES.len(),
            "profile {id}: rules_mm accepts only {}",
            RULES.join(", ")
        );
        Ok(())
    }
}
/// The user's own profiles: `fab-profiles.json` beside the app's other data.
pub fn profile_file() -> Result<PathBuf> {
    Ok(match std::env::var_os("CIRCUITFORGE_FAB_PROFILES") {
        Some(p) => p.into(),
        None => crate::active::directory()?.join("fab-profiles.json"),
    })
}
fn read_profiles(text: &str) -> Result<Vec<Profile>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct File {
        profiles: Vec<Profile>,
    }
    let mut all: Vec<Profile> = [2, 4, 6, 8].map(Profile::generic).into();
    for p in serde_json::from_str::<File>(text)?.profiles {
        p.check()?;
        ensure!(
            all.iter().all(|o| o.id != p.id),
            "profile id {} is used twice",
            p.id
        );
        all.push(p);
    }
    Ok(all)
}
/// Built-in and own profiles, and what is wrong with the file if it cannot be
/// used. A broken file never hides the built-in ones.
pub fn profiles() -> (Vec<Profile>, Option<String>) {
    let none = || read_profiles(r#"{"profiles":[]}"#).unwrap_or_default();
    let Ok(path) = profile_file() else {
        return (none(), None);
    };
    match fs::read_to_string(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (none(), None),
        Err(e) => (none(), Some(format!("{}: {e}", path.display()))),
        Ok(text) => match read_profiles(&text) {
            Ok(all) => (all, None),
            Err(e) => (none(), Some(format!("{}: {e:#}", path.display()))),
        },
    }
}
pub fn profile(id: &str) -> Result<Profile> {
    let (all, problem) = profiles();
    let known = all
        .iter()
        .map(|p| p.id.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    all.iter().find(|p| p.id == id).cloned().with_context(|| {
        format!(
            "unknown fabrication profile {id}, use one of: {known}{}",
            problem.map_or(String::new(), |p| format!(". Not read: {p}"))
        )
    })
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
pub(super) fn configure(file: &Path, profile: Option<&Profile>, placed: bool) -> Result<Value> {
    let mut settings: Value = serde_json::from_slice(&fs::read(file)?)?;
    ensure!(settings.is_object(), "invalid project file");
    if placed {
        courtyard_rules(&mut settings)?
    }
    if let Some(p) = profile {
        let board = object(&mut settings["board"])?;
        let design = object(&mut board["design_settings"])?;
        let rules = object(&mut design["rules"])?;
        for (key, &min) in &p.rules_mm {
            let existing = if rules[key].is_null() {
                0.
            } else {
                rules[key].as_f64().context("non-numeric board minimum")?
            };
            rules[key] = json!(min.max(existing));
        }
        settings["circuitforge_fab_profile"] = json!(p.id);
        settings["circuitforge_surface_finish"] = json!(p.finish);
        // Kept with the project, so it still opens where the file is missing.
        settings["circuitforge_fab_definition"] = json!(p);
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
    let saved = settings
        .get("circuitforge_fab_definition")
        .and_then(|v| serde_json::from_value::<Profile>(v.clone()).ok())
        .filter(|p| *id == p.id && p.check().is_ok());
    let profile = match saved {
        Some(p) => p,
        None => profile(id.as_str().context("invalid fabrication profile")?)?,
    };
    ensure!(
        settings["circuitforge_surface_finish"] == profile.finish,
        "stored profile finish mismatch"
    );
    let count = board["layers"]
        .as_array()
        .context("missing board layers")?
        .iter()
        .filter(|l| l.as_str().is_some_and(|l| l.ends_with(".Cu")))
        .count();
    ensure!(
        count == profile.copper_layers,
        "fabrication profile requires {} copper layers, found {count}. Select a matching profile.",
        profile.copper_layers
    );
    let mut effective = json!({});
    for (key, &min) in &profile.rules_mm {
        let val = &settings["board"]["design_settings"]["rules"][key];
        ensure!(
            val.as_f64().is_some_and(|x| x >= min),
            "profile minimum not met for {key}"
        );
        effective[key] = val.clone();
    }
    Ok(
        json!({"id":id,"copper_layers":count,"finish":profile.finish,"source":profile.source,"rules_mm":effective}),
    )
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

/// The distances that moved tracks keep. A project with custom rules can ask for
/// more in places, so there tracks come no closer than 1 mm unless they were.
pub(super) fn gaps(settings: &Value, custom: bool) -> board::Gaps {
    let rules = &settings["board"]["design_settings"]["rules"];
    let get = |k: &str, or: f64| rules[k].as_f64().unwrap_or(or);
    let class = settings["net_settings"]["classes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["clearance"].as_f64())
        .fold(0.2, f64::max);
    let copper = class.max(get("min_clearance", 0.));
    board::Gaps {
        copper: if custom { copper.max(1.) } else { copper },
        edge: get("min_copper_edge_clearance", 0.5),
        hole: get("min_hole_clearance", 0.25),
    }
}
/// Spacing by voltage, holes, solder reliefs and layer changes that are not needed.
pub(super) fn review_ipc(
    text: &str,
    validation: &mut Value,
    loads: &board::Loads,
    settings: &Value,
) -> Result<()> {
    let rule = settings["board"]["design_settings"]["rules"]["min_clearance"].as_f64();
    let class = settings["net_settings"]["classes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["clearance"].as_f64())
        .fold(0.2, f64::max);
    let found = board::ipc_review(text, loads, class.max(rule.unwrap_or(0.)))?;
    let split = board::router::stitch(text, settings)?;
    if let Some(all) = validation["advisories"].as_array_mut() {
        all.extend(split);
        let mut seen = std::collections::BTreeMap::<String, usize>::new();
        for f in found {
            let n = seen.entry(f["kind"].to_string()).or_default();
            *n += 1;
            if *n <= 20 {
                all.push(f);
            }
        }
    }
    Ok(())
}

/// Ask about tracks that are wider than their current or pad needs.
pub(super) fn review_widths(
    text: &str,
    validation: &mut Value,
    loads: &board::Loads,
) -> Result<()> {
    if let Some(all) = validation["advisories"].as_array_mut() {
        all.extend(board::wide_tracks(text, loads)?);
    }
    Ok(())
}

/// `before` is the original board's report when checking an edit. Edge findings it
/// already had stay visible as warnings, so an existing board can be fixed step by
/// step. Without it (saved board, manufacturing) all of them block. Overlapping
/// silkscreen only looks wrong, so it is a warning here and a question to the user
/// before manufacturing.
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
    if let Some(note) = newer_kicad(&report["kicad_version"]) {
        validation["notice"] = json!(note);
    }
    let mut advice = board::electrical_review(text)?;
    advice.extend(board::noise_review(text)?.into_iter().take(10));
    advice.extend(board::step_review(text)?);
    validation["advisories"] = json!(advice);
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
    let new = |kinds: &[&str]| -> Vec<&Value> {
        report["violations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| {
                v["type"].as_str().is_some_and(|k| kinds.contains(&k)) && !known.contains(&key(v))
            })
            .collect()
    };
    let silk = new(&["silk_overlap"]);
    validation["silk_overlaps"] = json!(silk.len());
    validation["silk_findings"] = json!(&silk[..silk.len().min(20)]);
    let critical = new(&["isolated_copper", "copper_edge_clearance"]);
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
    if !silk.is_empty() {
        issues.push(json!({"kind":"silk_overlap","count":silk.len(),"message":format!("{} place(s) where silkscreen text or lines overlap. They may print unreadable.", silk.len())}));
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
        let s = configure(&path, Some(&Profile::generic(2)), true)?;
        let f = active(&s, &json!({"layers":["F.Cu","B.Cu"]}))?;
        assert_eq!(f["rules_mm"]["min_track_width"], 0.35);
        assert_eq!(f["rules_mm"]["min_via_annular_width"], 0.2);
        assert!(job(br#"{"GeneralSpecs":{"LayerNumber":2,"Finish":"ENIG"}}"#, &f).is_err());
        assert!(job(br#"{"GeneralSpecs":{"LayerNumber":4,"Finish":"None"}}"#, &f).is_err());
        Ok(())
    }
    #[test]
    fn own_profiles_are_checked_and_saved_with_the_project() -> Result<()> {
        let own = r#"{"profiles":[{"id":"acme_6layer","copper_layers":6,"finish":"ENIG","source":"https://example.com",
            "rules_mm":{"min_track_width":0.1,"min_clearance":0.1,"min_through_hole_diameter":0.2,"min_via_annular_width":0.1,"min_via_diameter":0.4,"solder_mask_min_width":0.08}}]}"#;
        let all = read_profiles(own)?;
        assert_eq!(all.len(), 5);
        let p = all.last().unwrap();
        assert!(read_profiles(&own.replace("acme_6layer", "generic_2layer")).is_err());
        assert!(read_profiles(&own.replace("0.08", "0")).is_err());
        assert!(read_profiles(&own.replace("\"min_clearance\":0.1,", "")).is_err());
        assert!(read_profiles(&own.replace("rs\":6", "rs\":5")).is_err());
        let t = tempfile::tempdir()?;
        let path = t.path().join("board.kicad_pro");
        fs::write(&path, "{}")?;
        let s = configure(&path, Some(p), false)?;
        // Works from the project alone, without the profile file.
        let f = active(
            &s,
            &json!({"layers":["F.Cu","In1.Cu","In2.Cu","In3.Cu","In4.Cu","B.Cu"]}),
        )?;
        assert_eq!(
            (&f["id"], &f["rules_mm"]["min_track_width"]),
            (&json!("acme_6layer"), &json!(0.1))
        );
        assert!(active(&s, &json!({"layers":["F.Cu","B.Cu"]})).is_err());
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
            assert_eq!(v["silk_overlaps"], i32::from(kind == "silk_overlap"));
            if kind != "copper_edge_clearance" {
                assert_eq!(v["allowed"], true);
                // Overlaps are put to the user before manufacturing.
                let asked = v["manufacturing_issues"].as_array().unwrap().len();
                assert_eq!(asked, usize::from(kind == "silk_overlap"));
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
    fn an_edit_is_blocked_only_by_new_edge_findings() -> Result<()> {
        let finding = |a: &str, b: &str| json!({"severity":"warning","type":"copper_edge_clearance","items":[{"uuid":a},{"uuid":b}]});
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
