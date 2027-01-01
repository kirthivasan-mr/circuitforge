//! Candidate filtering is only a hint. Validate every selected module against its symbol.
use super::*;
use std::collections::BTreeMap;

fn glob(pattern: &str, text: &str) -> bool {
    let p = pattern.as_bytes();
    let t = text.as_bytes();
    let (mut i, mut j, mut star, mut resume) = (0, 0, None, 0);
    while j < t.len() {
        if i < p.len() && (p[i] == b'?' || p[i].eq_ignore_ascii_case(&t[j])) {
            i += 1;
            j += 1
        } else if p.get(i) == Some(&b'*') {
            i += 1;
            star = Some(i);
            resume = j
        } else if let Some(k) = star {
            resume += 1;
            j = resume;
            i = k
        } else {
            return false;
        }
    }
    p[i..].iter().all(|&c| c == b'*')
}
pub fn default_footprint(def: &Value) -> &str {
    layout::package(def["lib"].as_str().unwrap_or_default())
        .map(|p| p.0)
        .unwrap_or_else(|_| def["footprint"].as_str().unwrap_or_default())
}
pub fn candidate(def: &Value, id: &str) -> bool {
    let Some((group, name)) = id.split_once(':') else {
        return false;
    };
    if def["power"] == true {
        return false;
    }
    if def["footprint"] == id {
        return true;
    }
    let lib = def["lib"].as_str().unwrap_or_default();
    if let Ok((default, _)) = layout::package(lib)
        && default == id
    {
        return true;
    }
    let filters = def["ki_fp_filters"].as_str().unwrap_or_default();
    if filters
        .split_whitespace()
        .any(|pat| glob(pat, if pat.contains(':') { id } else { name }))
    {
        return true;
    }
    let family = match lib {
        "CircuitForge:Resistor" | "Device:R" | "Device:R_US" | "Device:R_Small" => "R",
        "CircuitForge:Capacitor" | "Device:C" | "Device:C_Small" => "C",
        "CircuitForge:Inductor" | "Device:L" | "Device:L_Small" => "L",
        "CircuitForge:Polarized_Capacitor" => {
            return group == "Capacitor_THT" && name.starts_with("CP_Radial_");
        }
        "CircuitForge:Diode" | "Device:D" => {
            return matches!(
                id,
                "Diode_SMD:D_SOD-123"
                    | "Diode_SMD:D_SOD-323"
                    | "Diode_SMD:D_SMA"
                    | "Diode_THT:D_DO-41_SOD81_P10.16mm_Horizontal"
            );
        }
        "CircuitForge:LED" => {
            return group == "LED_SMD" && name.starts_with("LED_")
                || matches!(id, "LED_THT:LED_D3.0mm" | "LED_THT:LED_D5.0mm");
        }
        _ if lib.starts_with("CircuitForge:Header_")
            || lib.starts_with("Connector_Generic:Conn_01x") =>
        {
            return group.starts_with("Connector_PinHeader_") && name.starts_with("PinHeader_1x");
        }
        _ if filters.is_empty() && def["footprint"].as_str().unwrap_or("").is_empty() => {
            return match def["prefix"].as_str() {
                Some("Q") => matches!(
                    id,
                    "Package_TO_SOT_SMD:SOT-23" | "Package_TO_SOT_SMD:SOT-223"
                ),
                // Generic pushbuttons ship without filters; accept tactile switch modules.
                Some("SW") => {
                    group.starts_with("Button_Switch_")
                        && (name.starts_with("SW_PUSH") || name.starts_with("SW_SPST"))
                }
                Some("U") => {
                    ["SOIC-", "TSSOP-", "QFN-", "DIP-", "SOT-23", "SOT-223"]
                        .iter()
                        .any(|p| name.starts_with(p))
                        && group.starts_with("Package_")
                }
                _ => false,
            };
        }
        _ => return false,
    };
    let base = match family {
        "R" => "Resistor",
        "C" => "Capacitor",
        _ => "Inductor",
    };
    (group == format!("{base}_SMD")
        && ["0402_1005", "0603_1608", "0805_2012", "1206_3216"]
            .iter()
            .any(|size| name == format!("{family}_{size}Metric")))
        || matches!(
            (family, id),
            (
                "R",
                "Resistor_THT:R_Axial_DIN0207_L6.3mm_D2.5mm_P7.62mm_Horizontal"
            ) | ("C", "Capacitor_THT:C_Disc_D5.0mm_W2.5mm_P2.50mm")
                | (
                    "L",
                    "Inductor_THT:L_Axial_L11.0mm_D4.5mm_P15.24mm_Horizontal_Fastron_MECC"
                )
        )
}
fn body(fp: &Node) -> Option<[f64; 2]> {
    let mut points = vec![];
    for g in fp.kids.iter().filter(|g| g.field("layer") == "F.Fab") {
        match g.tag() {
            "fp_rect" | "fp_line" => {
                for key in ["start", "end"] {
                    points.push(pos(g.all(key).next()?).ok()?)
                }
            }
            "fp_poly" => {
                for p in g.all("pts").next()?.all("xy") {
                    points.push(pos(p).ok()?)
                }
            }
            "fp_circle" => {
                let c = pos(g.all("center").next()?).ok()?;
                let e = pos(g.all("end").next()?).ok()?;
                let r = ((e[0] - c[0]) as f64).hypot((e[1] - c[1]) as f64).round() as i64;
                points.extend([c.map(|v| v - r), c.map(|v| v + r)])
            }
            "fp_arc" => {
                arc_points(g, &mut points).ok()?;
            }
            _ => (),
        }
    }
    if points.is_empty() {
        return None;
    }
    let size = [0, 1].map(|axis| {
        let coords = points.iter().map(|p| p[axis]);
        (coords.clone().max().unwrap() - coords.min().unwrap()) as f64 / 1e6
    });
    (size[0] > 0. && size[1] > 0.).then_some(size)
}
/// Check a package against its symbol. `any` also takes one outside the symbol's
/// footprint filters, which the user has chosen. Its pads must still match.
pub fn verify_as(def: &Value, id: &str, src: &str, any: bool) -> Result<Value> {
    let usual = candidate(def, id);
    ensure!(
        any || usual,
        "package {id} is outside the symbol's footprint filters. If the user wants this package, send any_package:true with the symbol"
    );
    let mut info = validate(def, id, &root(src)?)?;
    if !usual {
        info["outside_filters"] = json!(true);
    }
    Ok(info)
}
pub fn verify(def: &Value, id: &str, src: &str) -> Result<Value> {
    verify_as(def, id, src, false)
}
pub(super) fn validate(def: &Value, id: &str, fp: &Node) -> Result<Value> {
    ensure!(def["power"] != true, "a power symbol has no package");
    ensure!(
        fp.tag() == "footprint"
            && Some(fp.arg(1)) == id.split_once(':').map(|p| p.1)
            && fp.field("layer") == "F.Cu"
            && !has_outline(fp),
        "unexpected library geometry for {id}"
    );
    let pins = def["pins"].as_array().context("missing symbol pins")?;
    let mut map = BTreeMap::new();
    for pin in pins {
        let number = pin["number"].as_str().context("missing pin number")?;
        ensure!(
            !number.is_empty() && map.insert(number, number).is_none(),
            "empty or duplicate pin {number}"
        );
    }
    // A pin may own several copper pads (thermal pads with via pads, shield tabs).
    // Unnumbered pads are accepted only when they cannot carry a net: mechanical
    // holes and paste or mask apertures without copper.
    let mut seen: BTreeMap<&str, Vec<[i64; 2]>> = BTreeMap::new();
    let mut ignored = 0;
    let mut holes = 0;
    for pad in fp.all("pad") {
        let no = pad.arg(1);
        ensure!(pad.all("net").next().is_none(), "assigned pad {no}");
        if unnumbered(pad) {
            ignored += 1;
            holes += usize::from(pad.arg(2) == "np_thru_hole");
            continue;
        }
        ensure!(
            map.contains_key(no) && matches!(pad.arg(2), "thru_hole" | "smd"),
            "unmatched pad {no:?} in {id}"
        );
        let point = pos(pad.all("at").next().context("missing pad position")?)?;
        seen.entry(no).or_default().push(point);
    }
    // A mounting hole has no pins. Any copper pad was refused above.
    ensure!(
        !map.is_empty() || holes > 0,
        "no symbol pins for {id}. Only plain non-plated holes may have none"
    );
    if let Some(missing) = map.keys().find(|n| !seen.contains_key(*n)) {
        anyhow::bail!("no pad for pin {missing} in {id}");
    }
    let mut pitch = f64::INFINITY;
    let groups: Vec<_> = seen.values().collect();
    for (i, a) in groups.iter().enumerate() {
        for b in &groups[i + 1..] {
            for p in a.iter() {
                for q in b.iter() {
                    pitch = pitch.min(((p[0] - q[0]) as f64).hypot((p[1] - q[1]) as f64));
                }
            }
        }
    }
    ensure!(pitch > 0., "coincident pads with different numbers");
    let repeated: BTreeMap<_, _> = seen
        .iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|(k, v)| (*k, v.len()))
        .collect();
    Ok(
        json!({"footprint":id,"pin_to_pad":map,"pads_per_pin":repeated,"ignored_pads":ignored,"body_mm":body(fp),"pitch_mm":pitch.is_finite().then_some(pitch/1e6)}),
    )
}
/// True for a pad without a number that has no copper or is a non-plated hole.
/// Such pads never receive a net. An unnumbered copper pad is not unnumbered here
/// and fails verification, because it would be floating copper.
pub(super) fn unnumbered(pad: &Node) -> bool {
    if !pad.arg(1).is_empty() {
        return false;
    }
    let copper = pad
        .all("layers")
        .flat_map(|l| l.kids.iter().skip(1))
        .any(|l| l.s.trim_matches('"').ends_with(".Cu"));
    pad.arg(2) == "np_thru_hole" || !copper
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_mapping() {
        let d = json!({"lib":"Device:C","pins":[{"number":"1"},{"number":"2"}]});
        let name = "Capacitor_SMD:C_0402_1005Metric";
        let text = r#"(footprint "C_0402_1005Metric" (layer "F.Cu")
 (fp_rect (start -0.5 -0.25)(end 0.5 0.25)(layer "F.Fab"))
 (pad "2" smd rect (at 0.5 0))(pad "1" smd rect (at -0.5 0)))"#;
        let result = verify(&d, name, text).unwrap();
        assert_eq!(result["body_mm"], json!([1., 0.5]));
        assert_eq!(result["pitch_mm"], 1.);
        assert_eq!(result["pin_to_pad"]["2"], "2");
        for bad in [
            text.replace("\"2\"", "\"1\""),
            text.replace("\"2\"", "\"3\""),
            text.replace("(pad \"1\" smd rect (at -0.5 0))", ""),
            text.replace(")))", "))(pad \"\" smd rect (at 0 0)(layers \"F.Cu\")))"),
            text.replace(")))", "))(pad \"2\" smd rect (at -0.5 0)))"),
        ] {
            assert!(verify(&d, name, &bad).is_err())
        }
        // A mounting hole without pins, but no copper pad and no empty package.
        let hole =
            json!({"lib":"Mechanical:MountingHole","ki_fp_filters":"MountingHole*","pins":[]});
        let m3 = "MountingHole:MountingHole_3.2mm_M3";
        let plain = r#"(footprint "MountingHole_3.2mm_M3" (layer "F.Cu")
 (pad "" np_thru_hole circle (at 0 0)(size 3.2 3.2)(drill 3.2)(layers "*.Cu" "*.Mask")))"#;
        assert_eq!(verify(&hole, m3, plain).unwrap()["ignored_pads"], 1);
        for bad in [
            plain.replace("np_thru_hole", "thru_hole"),
            plain.replace("(pad \"\"", "(pad \"1\""),
            r#"(footprint "MountingHole_3.2mm_M3" (layer "F.Cu"))"#.into(),
        ] {
            assert!(verify(&hole, m3, &bad).is_err(), "{bad}")
        }
        // Repeated thermal pads and copper-free paste apertures are accepted.
        let ep = text.replace(
            ")))",
            "))(pad \"2\" thru_hole circle (at 0.9 0))(pad \"\" smd rect (at 0 0)(layers \"F.Paste\"))(pad \"\" np_thru_hole circle (at 0 1)))",
        );
        let ok = verify(&d, name, &ep).unwrap();
        assert_eq!(ok["pads_per_pin"]["2"], 2);
        assert_eq!(ok["ignored_pads"], 2);
        assert!(glob("SOIC*P1.??mm*", "SOIC-8_P1.27mm"));
        assert!(!glob("R_*", "C_0603"));
    }
}
