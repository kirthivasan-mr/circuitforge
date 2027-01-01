//! Placement from the schematic: all parts on an empty board, or the missing ones
//! on a board that already has some.
//! Pad assignments come from the resolved KiCad netlist and UUID-bound sheet symbols.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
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
    let sheets = [Sheet {
        path: String::new(),
        text: sch.into(),
    }];
    let made = populate_design(
        pcb,
        &sheets,
        netlist,
        placements,
        &Default::default(),
        load,
        uid,
    )?;
    ensure!(
        made.not_placed.is_empty(),
        "no default space for {}, supply placements or a larger board",
        made.not_placed.join(", ")
    );
    Ok(made.text)
}
/// Whether the board is round, and its width and height. None without an outline.
pub fn shape(pcb: &str) -> Result<Option<(bool, [i64; 2])>> {
    let n = root(pcb)?;
    Ok(outline_area(&n)
        .ok()
        .map(|area| (is_round(&n), area.map(|[lo, hi]| hi - lo))))
}

/// A schematic sheet and its place in the hierarchy: "" for the root sheet,
/// "/<sheet uuid>" for a child of it.
pub struct Sheet {
    pub path: String,
    pub text: String,
}
#[derive(Default)]
pub struct Options {
    /// Width and height of the working area on the blank template.
    pub area: Option<[i64; 2]>,
    /// The working area is the circle inside `area`.
    pub round: bool,
    /// Move overlapping parts apart instead of refusing them.
    pub spread: bool,
    /// Placements count from the top left corner of the board, not of the sheet.
    pub corner: bool,
    /// References that are left for a later layout.
    pub not_placed: BTreeSet<String>,
    /// Footprints that are drawn again from their changed library. Nothing else
    /// on the board is brought up to date then.
    pub refresh: BTreeSet<String>,
    /// Symbols whose footprints leave a board that already has parts.
    pub remove: BTreeSet<String>,
}
pub struct Populated {
    pub text: String,
    pub edges: Vec<Value>,
    /// The poses `spread` chose.
    pub placements: Option<Vec<Placement>>,
    /// Parts without a free place, and those the caller left out.
    pub not_placed: Vec<String>,
    /// What changed on a board that already had parts.
    pub changes: Option<Value>,
}
/// The board new parts are added to.
#[derive(Default)]
struct Site {
    limits: Option<placement::Limits>,
    round: bool,
    loops: Vec<Vec<[i64; 2]>>,
    /// Room taken by the parts, holes included.
    taken: Vec<(String, placement::Bounds)>,
    /// Position and angle by schematic link.
    saved: BTreeMap<String, ([i64; 2], f64)>,
}
/// The outline as loops, unless a rectangle or circle says it all.
pub(super) fn odd_shape(b: &Node) -> Vec<Vec<[i64; 2]>> {
    if placement::rectangle(b).is_ok() {
        return vec![];
    }
    outline::loops(b).unwrap_or_default()
}
pub(super) fn is_round(b: &Node) -> bool {
    placement::rectangle(b).is_ok_and(|(g, _, _)| g.tag() == "gr_circle")
}
/// Whether parts can only be added to this board, not laid out from scratch.
pub fn has_parts(pcb: &str) -> Result<bool> {
    Ok(root(pcb)?
        .kids
        .iter()
        .any(|n| matches!(n.tag(), "footprint" | "segment" | "arc" | "via" | "zone")))
}
/// Add the parts that are missing on a board and keep everything it has. New
/// parts stay inside the outline and clear of the saved ones.
fn extend(
    pcb: &str,
    sheets: &[Sheet],
    netlist: &str,
    placements: &[Placement],
    options: &Options,
    load: &dyn Fn(&str) -> Result<String>,
    uid: &dyn Fn(&str) -> String,
) -> Result<Populated> {
    let board = &root(pcb)?;
    let mut site = Site {
        round: is_round(board),
        loops: odd_shape(board),
        ..Default::default()
    };
    for f in board.all("footprint") {
        let reference = f
            .all("property")
            .find(|p| p.arg(1) == "Reference")
            .map_or("a part", |p| p.arg(2));
        let gone = f
            .field("path")
            .rsplit('/')
            .next()
            .is_some_and(|id| options.remove.contains(id));
        if !gone && let Some(room) = placement::Bounds::occupied(f)? {
            site.taken.push((reference.to_owned(), room));
        }
        let at = f.all("at").next().context("missing footprint pose")?;
        if !f.field("path").is_empty() {
            site.saved
                .insert(f.field("path").to_owned(), (pos(at)?, degrees(at)?));
        }
    }
    // Without an outline there is only the room beside the parts.
    site.limits = Some(outline_area(board).unwrap_or(placement::LIMITS));
    let blank = include_str!("legacy_blank.kicad_pcb");
    let mut made = build(
        blank, sheets, netlist, placements, options, &site, load, uid,
    )?;
    let (text, changes) = sync::merge(pcb, &made.text, &options.remove, &options.refresh, false)?;
    made.text = text;
    made.changes = Some(changes);
    Ok(made)
}
/// Whether this is the untouched CircuitForge template, whose outline is only a
/// working area that is fitted to the parts afterwards.
pub fn is_template(pcb: &str) -> Result<bool> {
    let parsed = root(pcb)?;
    let mut normalized = pcb.to_string();
    if let Some(title) = parsed.all("title_block").next() {
        let Some(rect) = parsed.all("gr_rect").next() else {
            return Ok(false);
        };
        let id = rect.field("uuid");
        if id.len() != 36 || !id.bytes().all(|x| x == b'-' || x.is_ascii_hexdigit()) {
            return Ok(false);
        }
        let Some(start) = pcb[..title.r.start].strip_suffix(' ').map(str::len) else {
            return Ok(false);
        };
        normalized.replace_range(start..title.r.end, "");
        normalized = normalized.replace(id, "ab215da6-12ed-415b-b301-92e73bf37091");
    }
    let normalized = page::as_blank(&normalized);
    Ok([
        include_str!("../../../samples/Blank/Blank.kicad_pcb"),
        include_str!("legacy_blank.kicad_pcb"),
    ]
    .iter()
    .any(|t| normalized.trim().replace('\r', "") == t.trim().replace('\r', "")))
}
/// The area inside a board's own outline.
pub(super) fn outline_area(b: &Node) -> Result<placement::Limits> {
    let mut points = vec![];
    for g in b.kids.iter().filter(|g| g.field("layer") == "Edge.Cuts") {
        let get = |key: &str| pos(g.all(key).next().context("outline point")?);
        match g.tag() {
            "gr_rect" | "gr_line" => points.extend([get("start")?, get("end")?]),
            "gr_arc" => {
                arc_points(g, &mut points)?;
            }
            "gr_circle" => {
                let (lo, hi, _) = circle_bounds(g)?;
                points.extend([lo, hi]);
            }
            "gr_poly" => {
                for p in g.all("pts").flat_map(|p| p.all("xy")) {
                    points.push(pos(p)?);
                }
            }
            _ => (),
        }
    }
    ensure!(
        !points.is_empty(),
        "this board has no outline. Draw one on Edge.Cuts first, or start from a new CircuitForge project"
    );
    let area = [0, 1].map(|i| {
        let axis = points.iter().map(|p| p[i]);
        [axis.clone().min().unwrap(), axis.max().unwrap()]
    });
    ensure!(
        area.iter().all(|[lo, hi]| hi - lo >= 2_000_000),
        "the board outline is too small"
    );
    Ok(area)
}

pub fn populate_design(
    pcb: &str,
    sheets: &[Sheet],
    netlist: &str,
    placements: &[Placement],
    options: &Options,
    load: impl Fn(&str) -> Result<String>,
    uid: impl Fn(&str) -> String,
) -> Result<Populated> {
    if !is_template(pcb)? && has_parts(pcb)? {
        return extend(pcb, sheets, netlist, placements, options, &load, &uid);
    }
    let site = Site::default();
    build(
        pcb, sheets, netlist, placements, options, &site, &load, &uid,
    )
}

#[allow(clippy::too_many_arguments)]
fn build(
    pcb: &str,
    sheets: &[Sheet],
    netlist: &str,
    placements: &[Placement],
    options: &Options,
    site: &Site,
    load: &dyn Fn(&str) -> Result<String>,
    uid: &dyn Fn(&str) -> String,
) -> Result<Populated> {
    let parsed = root(pcb)?;
    let template = is_template(pcb)?;
    if !template {
        ensure!(
            parsed.tag() == "kicad_pcb"
                && matches!(parsed.field("version"), "20241229" | "20260206"),
            "a starter layout needs a KiCad 9 or 10 board. Upgrade this one in KiCad first"
        );
    }
    let limits = match options.area {
        _ if site.limits.is_some() => site.limits.unwrap(),
        _ if !template => outline_area(&parsed)?,
        Some(size) => {
            ensure!(
                size.iter().all(|v| (2_000_000..=500_000_000).contains(v)),
                "board width and height must be 2 to 500 mm"
            );
            let corner = outline_area(&parsed)?.map(|a| a[0]);
            [0, 1].map(|i| [corner[i], corner[i] + size[i]])
        }
        None => outline_area(&parsed)?,
    };
    let round = if site.limits.is_some() {
        site.round
    } else if template {
        options.round && options.area.is_some()
    } else {
        is_round(&parsed)
    };
    let source = netlist;
    let mut netlist = resolved(source)?;
    let roots = sheets
        .iter()
        .map(|s| root(&s.text))
        .collect::<Result<Vec<_>>>()?;
    let library = schematic::library()?;
    const MOST: usize = 200;
    let placed: usize = netlist.components.iter().map(|c| c.ids.len()).sum();
    let drawn: usize = roots
        .iter()
        .flat_map(|r| r.all("symbol"))
        .filter(|s| s.field("on_board") != "no" && !schematic::is_power(s))
        .count();
    ensure!(
        netlist.sheets.len() == sheets.len(),
        "a sheet that is used more than once cannot be laid out here. Use KiCad for repeated sheets"
    );
    ensure!(
        (1..=MOST).contains(&netlist.components.len()),
        "starter layout requires 1 to {MOST} symbols, found {}",
        netlist.components.len()
    );
    ensure!(
        placed == drawn,
        "{drawn} symbols are drawn but KiCad's netlist has {placed}. Check for duplicate or missing references"
    );
    netlist.signals.sort_by(|a, b| a.name.cmp(&b.name));
    // A single-pin net is allowed only where the sheet flags that pin no_connect.
    let mut flagged_pins = std::collections::HashSet::new();
    for (node, sheet) in roots.iter().zip(sheets) {
        let flags = node
            .all("no_connect")
            .map(|v| pos(v.all("at").next().context("missing no_connect position")?))
            .collect::<Result<std::collections::HashSet<_>>>()?;
        if flags.is_empty() {
            continue;
        }
        let scene = schematic::scene(&sheet.text)?;
        for s in scene["symbols"].as_array().into_iter().flatten() {
            for p in s["pins"].as_array().into_iter().flatten() {
                let at: [i64; 2] = serde_json::from_value(p["xy_nm"].clone())?;
                if flags.contains(&at)
                    && let (Some(r), Some(n)) = (s["ref"].as_str(), p["number"].as_str())
                {
                    flagged_pins.insert(format!("{r}.{n}"));
                }
            }
        }
    }
    let first_code = parsed
        .all("net")
        .filter_map(|n| n.arg(1).parse::<usize>().ok())
        .max()
        .unwrap_or(0)
        + 1;
    let mut nets = BTreeMap::new();
    let mut extra = String::new();
    let mut unconnected = vec![];
    for (i, net) in netlist.signals.iter().enumerate() {
        let flagged = net.pins.len() == 1
            && flagged_pins.contains(&format!("{}.{}", net.pins[0].reference, net.pins[0].number));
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
            let entry = format!("(net {} {name})", i + first_code);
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
    let shifted: Vec<Placement>;
    let placements = if options.corner {
        let step = |v: i64| (v as f64 / placement::GRID as f64).round() as i64 * placement::GRID;
        shifted = placements
            .iter()
            .cloned()
            .map(|mut p| {
                p.x_nm += step(limits[0][0]);
                p.y_nm += step(limits[1][0]);
                p
            })
            .collect();
        shifted.as_slice()
    } else {
        placements
    };
    let overrides = placement::overrides(&netlist, placements, &limits)?;
    let mut plan = placement::Plan::new(limits);
    plan.round = round;
    plan.loops = if site.limits.is_some() {
        site.loops.clone()
    } else if template {
        vec![]
    } else {
        odd_shape(&parsed)
    };
    plan.fixed = site.taken.clone();
    if let Some(r) = options
        .not_placed
        .iter()
        .find(|r| !netlist.components.iter().any(|c| c.reference == **r))
    {
        anyhow::bail!("unknown reference {r} in not_placed");
    }
    let mut moved = vec![];
    let mut added = 0;
    let mut order = placement::order(&netlist)?;
    if !plan.fixed.is_empty() {
        // Stated positions first. The other parts take the room that is left.
        order.sort_by_key(|&i| !overrides.contains_key(netlist.components[i].reference.as_str()));
    }
    for index in order {
        let c = &netlist.components[index];
        if options.not_placed.contains(&c.reference) {
            nets.retain(|(r, _), _| *r != c.reference);
            continue;
        }
        // One symbol, or every unit of a multi-unit part, on any sheet.
        let mut units = vec![];
        for id in &c.ids {
            let mut found = roots.iter().zip(sheets).flat_map(|(r, s)| {
                r.all("symbol")
                    .filter(|n| n.field("uuid") == id.as_str())
                    .map(move |n| (r, s, n))
            });
            let unit = found
                .next()
                .with_context(|| format!("unresolved symbol of {}", c.reference))?;
            ensure!(
                found.next().is_none()
                    && id.len() == 36
                    && id.bytes().all(|x| x == b'-' || x.is_ascii_hexdigit())
                    && (!unit.1.path.is_empty()
                        || unit
                            .2
                            .all("property")
                            .any(|p| p.arg(1) == "Reference" && p.arg(2) == c.reference)),
                "ambiguous symbol identity of {}",
                c.reference
            );
            units.push(unit);
        }
        units.sort_by_key(|(_, _, n)| n.field("unit").parse::<usize>().unwrap_or(1));
        let &(src, sheet, sym) = units.first().context("component without a symbol")?;
        let id = sym.field("uuid");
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
            schematic::check_cache(src, lib)?;
            library
                .iter()
                .find(|d| d["lib"] == lib)
                .context("unknown built-in")?
        } else {
            &detail
        };
        let pins = def["pins"].as_array().context("missing library pins")?;
        // The sheet can hold another electrical type than the built-in library.
        let kind = |pin: &Value| -> Value {
            let saved = detail["pins"].as_array().into_iter().flatten();
            saved
                .filter(|p| p["number"] == pin["number"])
                .map(|p| p["electrical_type"].clone())
                .next()
                .unwrap_or_else(|| pin["electrical_type"].clone())
        };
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
                .with_context(|| {
                    format!(
                        "pin {number} of {} is not on the schematic. Place every unit of this part",
                        c.reference
                    )
                })?;
            let alternate = units
                .iter()
                .flat_map(|(_, _, n)| n.all("pin"))
                .find(|p| p.arg(1) == number)
                .map(|p| p.field("alternate"))
                .unwrap_or("");
            let selected = pin["alternates"]
                .as_array()
                .and_then(|list| list.iter().find(|p| p["name"] == alternate));
            let kind = selected.map_or_else(|| kind(pin), |p| p["electrical_type"].clone());
            let selected = selected.unwrap_or(pin);
            let text = format!(
                " {entry} (pinfunction {}) (pintype {})",
                selected["name"], kind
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
            // A mounting hole has no connected pads. Its origin is the hole.
            (coords.clone().min().unwrap_or(0) + coords.max().unwrap_or(0)) / 2
        });
        let asked = overrides.get(c.reference.as_str()).copied();
        let (xy, rotation) =
            if let Some(&(xy, angle)) = site.saved.get(&format!("{}/{id}", sheet.path)) {
                if asked.is_some_and(|p| {
                    [p.x_nm, p.y_nm] != xy || f64::from(p.rotation) != angle.rem_euclid(360.)
                }) {
                    moved.push(c.reference.as_str());
                }
                (xy, 0)
            } else {
                let shape = placement::Bounds::courtyard(&fp)
                    .with_context(|| format!("courtyard for {name}"))?;
                let count = netlist.components.len();
                let Some(pose) = plan.place(&c.reference, count, center, shape, asked)? else {
                    continue;
                };
                added += 1;
                pose
            };
        for (key, value) in [("Reference", &c.reference), ("Value", &c.value)] {
            let mut fields = fp.all("property").filter(|p| p.arg(1) == key);
            let field = fields.next().context("library field missing")?;
            ensure!(fields.next().is_none(), "duplicate library field");
            patches.push((field.kids[2].r.clone(), serde_json::to_string(value)?));
        }
        patches.push((fp.kids[1].r.clone(), serde_json::to_string(name)?));
        let mut pose = format!(
            r#" (uuid "{}") (at {} {rotation}) (path "{}/{id}")"#,
            uid(id),
            edit::point(xy)?,
            sheet.path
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
    ensure!(
        moved.is_empty(),
        "{} already on the board at another place. Leave out their placements, or move them with cf_draft moves in a separate draft",
        moved.join(", ")
    );
    let skipped: Vec<String> = options.not_placed.iter().cloned().collect();
    if options.spread {
        let (poses, left_out) = plan.spread()?;
        let not_placed: BTreeSet<String> = left_out.into_iter().chain(skipped).collect();
        let again = Options {
            area: options.area,
            round: options.round,
            spread: false,
            corner: false,
            not_placed: not_placed.clone(),
            remove: BTreeSet::new(),
            refresh: BTreeSet::new(),
        };
        let sorted: Vec<Sheet> = sheets
            .iter()
            .map(|s| Sheet {
                path: s.path.clone(),
                text: s.text.clone(),
            })
            .collect();
        let mut out = build(pcb, &sorted, source, &poses, &again, site, load, uid)?;
        out.placements = Some(poses);
        return Ok(out);
    }
    plan.finish()?;
    ensure!(
        added > 0 || !site.saved.is_empty(),
        "none of the parts fit on this board. Use smaller parts or ask the user for a larger board"
    );
    let not_placed: Vec<String> = plan.left_out.iter().cloned().chain(skipped).collect();
    ensure!(nets.is_empty(), "unmapped netlist pins");
    // The exact Blank template omits back mask and paste. KiCad silently
    // skips disabled layers even when explicitly requested for plotting.
    let blank = root(pcb)?;
    let end = blank.r.end - 1;
    if !template {
        // Someone's own board keeps its layers and outline.
        return Ok(Populated {
            text: edit::apply(pcb, vec![(end..end, extra)])?,
            edges: plan.edges,
            placements: options.corner.then(|| placements.to_vec()),
            not_placed,
            changes: None,
        });
    }
    let layers = blank.all("layers").next().context("template layers")?;
    let standard = r#"(layers (0 "F.Cu" signal) (2 "B.Cu" signal)
      (13 "F.Paste" user) (15 "B.Paste" user)
      (5 "F.SilkS" user "F.Silkscreen") (7 "B.SilkS" user "B.Silkscreen")
      (1 "F.Mask" user) (3 "B.Mask" user) (25 "Edge.Cuts" user)
      (31 "F.CrtYd" user "F.Courtyard") (29 "B.CrtYd" user "B.Courtyard")
      (35 "F.Fab" user) (33 "B.Fab" user))"#;
    let text = edit::apply(
        pcb,
        vec![(layers.r.clone(), standard.into()), (end..end, extra)],
    )?;
    Ok(Populated {
        text,
        edges: plan.edges,
        placements: options.corner.then(|| placements.to_vec()),
        not_placed,
        changes: None,
    })
}
