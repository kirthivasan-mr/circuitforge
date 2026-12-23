//! One-way initial placement on the unmodified New circuit board.
//! Pad assignments come from the resolved KiCad netlist and UUID-bound sheet symbols.
use super::*;
use std::collections::BTreeMap;
// Built-in defaults are explicit. Installed alternatives must pass verification.
// pin and pad identifiers keep mapping independent of file order.
type Mapping = &'static [(&'static str, &'static str)];
pub(super) fn package(lib: &str) -> Result<(&'static str, Mapping)> {
    const PINS: &[(&str, &str)] = &[
        ("1", "1"),
        ("2", "2"),
        ("3", "3"),
        ("4", "4"),
        ("5", "5"),
        ("6", "6"),
        ("7", "7"),
        ("8", "8"),
    ];
    let (name, count) = match lib.strip_prefix("CircuitForge:").unwrap_or("") {
        "LED" => ("LED_THT:LED_D5.0mm", 2),
        "Diode" => ("Diode_THT:D_DO-35_SOD27_P7.62mm_Horizontal", 2),
        "Resistor" => (
            "Resistor_THT:R_Axial_DIN0207_L6.3mm_D2.5mm_P7.62mm_Horizontal",
            2,
        ),
        "Battery" => ("Battery:BatteryHolder_Keystone_103_1x20mm", 2),
        "Capacitor" => ("Capacitor_SMD:C_0805_2012Metric", 2),
        "Polarized_Capacitor" => ("Capacitor_THT:CP_Radial_D5.0mm_P2.00mm", 2),
        "Inductor" => ("Inductor_SMD:L_0805_2012Metric", 2),
        "Crystal" => ("Crystal:Crystal_HC49-U_Vertical", 2),
        "Switch" => (
            "Button_Switch_THT:SW_PUSH_1P1T_6x3.5mm_H4.3_APEM_MJTP1243",
            2,
        ),
        "Fuse" => ("Fuse:Fuseholder_TR5_Littelfuse_No560_No460", 2),
        "Header_2" => (
            "Connector_PinHeader_2.54mm:PinHeader_1x02_P2.54mm_Vertical",
            2,
        ),
        "Header_3" => (
            "Connector_PinHeader_2.54mm:PinHeader_1x03_P2.54mm_Vertical",
            3,
        ),
        "Header_4" => (
            "Connector_PinHeader_2.54mm:PinHeader_1x04_P2.54mm_Vertical",
            4,
        ),
        "Header_6" => (
            "Connector_PinHeader_2.54mm:PinHeader_1x06_P2.54mm_Vertical",
            6,
        ),
        "Header_8" => (
            "Connector_PinHeader_2.54mm:PinHeader_1x08_P2.54mm_Vertical",
            8,
        ),
        _ => anyhow::bail!("unknown built-in symbol"),
    };
    Ok((name, &PINS[..count]))
}

pub fn populate(
    pcb: &str,
    sch: &str,
    netlist: &str,
    placements: &[Placement],
    load: impl Fn(&str) -> Result<String>,
    uid: impl Fn(&str) -> String,
) -> Result<String> {
    Ok(populate_with_edges(pcb, sch, netlist, placements, load, uid)?.0)
}

pub fn populate_with_edges(
    pcb: &str,
    sch: &str,
    netlist: &str,
    placements: &[Placement],
    load: impl Fn(&str) -> Result<String>,
    uid: impl Fn(&str) -> String,
) -> Result<(String, Vec<Value>)> {
    let parsed = root(pcb)?;
    let mut normalized = pcb.to_string();
    if let Some(title) = parsed.all("title_block").next() {
        let rect = parsed.all("gr_rect").next().context("template rectangle")?;
        let id = rect.field("uuid");
        ensure!(
            id.len() == 36 && id.bytes().all(|x| x == b'-' || x.is_ascii_hexdigit()),
            "invalid outline UUID"
        );
        let start = pcb[..title.r.start]
            .strip_suffix(' ')
            .context("unexpected template title")?
            .len();
        normalized.replace_range(start..title.r.end, "");
        normalized = normalized.replace(id, "ab215da6-12ed-415b-b301-92e73bf37091");
    }
    ensure!(
        [
            include_str!("../../../samples/Blank/Blank.kicad_pcb"),
            include_str!("legacy_blank.kicad_pcb")
        ]
        .iter()
        .any(|t| normalized.trim().replace('\r', "") == t.trim().replace('\r', "")),
        "requires the original empty CircuitForge template board"
    );
    let mut netlist = resolved(netlist)?;
    let src = root(sch)?;
    let library = schematic::library()?;
    ensure!(
        netlist.sheets.len() == 1
            && netlist.components.len()
                == src
                    .all("symbol")
                    .filter(|s| s.field("on_board") != "no")
                    .count()
            && (1..=40).contains(&netlist.components.len()),
        "starter layout requires 1–40 symbols on a single sheet"
    );
    netlist.signals.sort_by(|a, b| a.name.cmp(&b.name));
    // A single-pin net is allowed only where the sheet flags that pin no_connect.
    let flags = src
        .all("no_connect")
        .map(|v| pos(v.all("at").next().context("missing no_connect position")?))
        .collect::<Result<std::collections::HashSet<_>>>()?;
    let sheet = if flags.is_empty() {
        Value::Null
    } else {
        schematic::scene(sch)?
    };
    let pin_at = |reference: &str, number: &str| -> Option<[i64; 2]> {
        let sym = sheet["symbols"]
            .as_array()?
            .iter()
            .find(|s| s["ref"] == reference)?;
        let pin = sym["pins"]
            .as_array()?
            .iter()
            .find(|p| p["number"] == number)?;
        serde_json::from_value(pin["xy_nm"].clone()).ok()
    };
    let mut nets = BTreeMap::new();
    let mut extra = String::new();
    let mut unconnected = vec![];
    for (i, net) in netlist.signals.iter().enumerate() {
        let flagged = net.pins.len() == 1
            && pin_at(&net.pins[0].reference, &net.pins[0].number)
                .is_some_and(|p| flags.contains(&p));
        if net.name.is_empty() || (net.pins.len() < 2 && !flagged) {
            ensure!(!net.pins.is_empty(), "empty net without pins");
            unconnected.extend(
                net.pins
                    .iter()
                    .map(|p| format!("{}.{}", p.reference, p.number)),
            );
        }
        let name = serde_json::to_string(&net.name)?;
        let entry = if parsed.named_nets() {
            format!("(net {name})")
        } else {
            let entry = format!("(net {} {name})", i + 1);
            extra.push_str(&entry);
            entry
        };
        for pin in &net.pins {
            ensure!(
                nets.insert((pin.reference.clone(), pin.number.clone()), entry.clone())
                    .is_none(),
                "ambiguous pad mapping"
            );
        }
    }
    ensure!(
        unconnected.is_empty(),
        "connect all pins before creating a PCB. Unconnected pins: {}. Wire them or flag intentionally unused pins with no_connect, e.g. [\"U1.5\"]",
        unconnected.join(", ")
    );
    netlist
        .components
        .sort_by(|a, b| a.reference.cmp(&b.reference));
    let overrides = placement::overrides(&netlist, placements)?;
    let mut plan = placement::Plan::default();
    for index in placement::order(&netlist)? {
        let c = &netlist.components[index];
        ensure!(c.ids.len() == 1, "expected a single symbol");
        let id = &c.ids[0];
        let mut found = src.all("symbol").filter(|s| s.field("uuid") == id.as_str());
        let sym = found.next().context("unresolved symbol")?;
        ensure!(
            found.next().is_none()
                && id.len() == 36
                && id.bytes().all(|x| x == b'-' || x.is_ascii_hexdigit())
                && sym
                    .all("property")
                    .any(|p| p.arg(1) == "Reference" && p.arg(2) == c.reference),
            "ambiguous symbol identity"
        );
        let lib = sym.field("lib_id");
        ensure!(lib == c.library, "mismatched library identity");
        let mut cached = src
            .all("lib_symbols")
            .flat_map(|n| n.all("symbol"))
            .filter(|n| n.arg(1) == lib);
        let embedded = cached.next().context("missing symbol definition")?;
        ensure!(cached.next().is_none(), "duplicate symbol definition");
        let detail = schematic::definition(embedded);
        let def = if lib.starts_with("CircuitForge:") {
            schematic::check_cache(&src, lib)?;
            library
                .iter()
                .find(|d| d["lib"] == lib)
                .context("unknown built-in")?
        } else {
            &detail
        };
        let pins = def["pins"].as_array().context("missing library pins")?;
        let name = sym
            .all("property")
            .find(|f| f.arg(1) == "Footprint")
            .context("missing package property")?
            .arg(2);
        ensure!(
            !name.is_empty() && (c.footprint.is_empty() || c.footprint == name),
            "missing or inconsistent package for {}",
            c.reference
        );
        let file = load(name)?;
        let fp = root(&file)?;
        packages::validate(def, name, &fp)
            .with_context(|| format!("{} package {name}", c.reference))?;
        let mut patches = vec![];
        let mut centres = vec![];
        for pin in pins {
            let number = pin["number"].as_str().context("missing pin number")?;
            let entry = nets
                .remove(&(c.reference.clone(), number.to_owned()))
                .context("unresolved mapped pin")?;
            let alternate = sym
                .all("pin")
                .find(|p| p.arg(1) == number)
                .map(|p| p.field("alternate"))
                .unwrap_or("");
            let selected = pin["alternates"]
                .as_array()
                .and_then(|list| list.iter().find(|p| p["name"] == alternate))
                .unwrap_or(pin);
            let text = format!(
                " {entry} (pinfunction {}) (pintype {})",
                selected["name"], selected["electrical_type"]
            );
            // Verified above: one or more copper pads carry this number and none has a net.
            let mut mapped = 0;
            for pad in fp.all("pad").filter(|p| p.arg(1) == number) {
                ensure!(
                    matches!(pad.arg(2), "thru_hole" | "smd") && pad.all("net").next().is_none(),
                    "assigned library pad"
                );
                centres.push(pos(pad.all("at").next().context("missing pad pose")?)?);
                let end = pad.r.end - 1;
                patches.push((end..end, text.clone()));
                mapped += 1;
            }
            ensure!(mapped > 0, "missing mapped pad");
        }
        let center = [0, 1].map(|axis| {
            let coords = centres.iter().map(|p| p[axis]);
            (coords.clone().min().unwrap() + coords.max().unwrap()) / 2
        });
        let (xy, rotation) = plan.place(
            &c.reference,
            netlist.components.len(),
            center,
            placement::Bounds::courtyard(&fp).with_context(|| format!("courtyard for {name}"))?,
            overrides.get(c.reference.as_str()).copied(),
        )?;
        for (key, value) in [("Reference", &c.reference), ("Value", &c.value)] {
            let mut fields = fp.all("property").filter(|p| p.arg(1) == key);
            let field = fields.next().context("library field missing")?;
            ensure!(fields.next().is_none(), "duplicate library field");
            patches.push((field.kids[2].r.clone(), serde_json::to_string(value)?));
        }
        patches.push((fp.kids[1].r.clone(), serde_json::to_string(name)?));
        let mut pose = format!(
            r#" (uuid "{}") (at {} {rotation}) (path "/{id}")"#,
            uid(id),
            edit::point(xy)?
        );
        for (key, v) in &c.properties {
            let text = serde_json::to_string(v)?;
            if let Some(field) = fp.all("property").find(|p| p.arg(1) == key) {
                patches.push((field.kids[2].r.clone(), text));
            } else {
                let property_id = uid(&format!("{id}/property/{key}"));
                pose.push_str(&format!(r#" (property "{key}" {text} (at 0 0 {rotation}) (layer "F.Fab") (uuid "{property_id}") (hide yes) (effects (font (size 1 1))))"#));
            }
        }
        let mut occurrences: BTreeMap<&str, usize> = BTreeMap::new();
        for (i, item) in fp.kids.iter().enumerate().skip(2) {
            if rotation != 0 && matches!(item.tag(), "pad" | "property" | "fp_text") {
                let at = item.all("at").next().context("missing local pose")?;
                pos(at)?;
                edit::angle(at, (rotation / 90) as u8, &mut patches)?;
            }
            match item.tag() {
                "version" | "generator" | "generator_version" | "uuid" => {
                    patches.push((item.r.clone(), String::new()))
                }
                // Footprint rule areas (antenna or sensor keepouts) are stored in board
                // coordinates, so move and turn the outline with the footprint.
                "zone" => {
                    ensure!(
                        item.all("keepout").next().is_some()
                            && item.all("net").next().is_none()
                            && item.all("filled_polygon").next().is_none(),
                        "only keepout rule areas are supported in library footprints"
                    );
                    let (sin, cos) = match rotation.rem_euclid(360) {
                        0 => (0, 1),
                        90 => (1, 0),
                        180 => (0, -1),
                        270 => (-1, 0),
                        _ => anyhow::bail!("unsupported rotation"),
                    };
                    for poly in item.all("polygon") {
                        for p in poly.all("pts").flat_map(|p| p.all("xy")) {
                            let [x, y] = pos(p)?;
                            let at = [xy[0] + x * cos + y * sin, xy[1] - x * sin + y * cos];
                            patches.push((p.r.clone(), format!("(xy {})", edit::point(at)?)));
                        }
                    }
                    let uuid = item.all("uuid").next().context("zone without UUID")?;
                    patches.push((
                        uuid.r.clone(),
                        format!(r#"(uuid "{}")"#, uid(&format!("{id}/zone/{i}"))),
                    ));
                }
                "at" | "path" | "group" => anyhow::bail!("unsupported library item"),
                "layer" => patches.push((item.r.end..item.r.end, std::mem::take(&mut pose))),
                _ => {}
            }
            if matches!(item.tag(), "pad" | "property" | "point") || item.tag().starts_with("fp_") {
                let key = if item.tag() == "pad" {
                    // The first pad of a number keeps the historical key; repeats are indexed.
                    let k = occurrences.entry(item.arg(1)).or_default();
                    *k += 1;
                    match (*k, item.arg(1)) {
                        (_, "") => format!("{id}/item/{i}"),
                        (1, no) => format!("{id}/{no}"),
                        (n, no) => format!("{id}/{no}#{n}"),
                    }
                } else {
                    format!("{id}/item/{i}")
                };
                let uuid = format!(r#" (uuid "{}")"#, uid(&key));
                let end = item.r.end - 1;
                patches.push((
                    item.all("uuid").next().map_or(end..end, |n| n.r.clone()),
                    uuid,
                ));
            }
        }
        extra.push_str(&edit::apply(&file, patches)?);
    }
    ensure!(nets.is_empty(), "unmapped netlist pins");
    // The exact Blank template omits back mask and paste. KiCad silently
    // skips disabled layers even when explicitly requested for plotting.
    let blank = root(pcb)?;
    let layers = blank.all("layers").next().context("template layers")?;
    let standard = r#"(layers (0 "F.Cu" signal) (2 "B.Cu" signal)
      (13 "F.Paste" user) (15 "B.Paste" user)
      (5 "F.SilkS" user "F.Silkscreen") (7 "B.SilkS" user "B.Silkscreen")
      (1 "F.Mask" user) (3 "B.Mask" user) (25 "Edge.Cuts" user)
      (31 "F.CrtYd" user "F.Courtyard") (29 "B.CrtYd" user "B.Courtyard")
      (35 "F.Fab" user) (33 "B.Fab" user))"#;
    let end = blank.r.end - 1;
    let text = edit::apply(
        pcb,
        vec![(layers.r.clone(), standard.into()), (end..end, extra)],
    )?;
    Ok((text, plan.edges))
}
