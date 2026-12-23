//! Schematic scenes and token-level changes to saved sheets.
use super::{edit::*, *};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
const LIB: &str = include_str!("library.kicad_sym");
fn prop<'a>(n: &Node<'a>, key: &str) -> &'a str {
    n.all("property")
        .find(|p| p.arg(1) == key)
        .map_or("", |p| p.arg(2))
}
fn num(s: &str) -> f64 {
    s.parse().unwrap_or_default()
}
fn pair(n: &Node) -> [f64; 2] {
    [num(n.arg(1)), num(n.arg(2))]
}
fn xy(n: &Node, k: &str) -> [f64; 2] {
    n.all(k).next().map(pair).unwrap_or_default()
}
fn angle(n: &Node) -> f64 {
    n.all("at").next().map_or(0., |at| num(at.arg(3)))
}
fn points(n: &Node) -> Vec<[f64; 2]> {
    n.all("pts").flat_map(|p| p.all("xy").map(pair)).collect()
}
fn hidden_display(n: &Node) -> bool {
    let is_hide = |item: &Node| item.s == "hide" || (item.tag() == "hide" && item.arg(1) != "no");
    n.kids.iter().any(is_hide)
        || n.all("effects")
            .any(|effects| effects.kids.iter().any(is_hide))
}
pub(super) fn definition(n: &Node) -> Value {
    let mut pins = vec![];
    let mut art = vec![];
    for sub in n.all("symbol") {
        let mut pieces = sub.arg(1).rsplit('_');
        if pieces.next() == Some("2") {
            continue;
        }
        let unit = pieces
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        for g in &sub.kids {
            let pts = match g.tag() {
                "polyline" => points(g),
                "rectangle" => vec![xy(g, "start"), xy(g, "end")],
                "arc" => vec![xy(g, "start"), xy(g, "mid"), xy(g, "end")],
                "circle" => vec![xy(g, "center")],
                "pin" => {
                    pins.push(json!({"unit":unit,"number":g.field("number"),"electrical_type":g.arg(1),"alternates":g.all("alternate").map(|a|json!({"name":a.arg(1),"electrical_type":a.arg(2)})).collect::<Vec<_>>(),"name":g.field("name"),"xy":xy(g,"at"),"angle":angle(g),"length":num(g.field("length")),"hidden":hidden_display(g)}));
                    continue;
                }
                _ => continue,
            };
            art.push(
                json!({"unit":unit,"kind":g.tag(),"points":pts,"radius":num(g.field("radius"))}),
            );
        }
    }
    let pin_names = n.all("pin_names").next();
    let pin_numbers = n.all("pin_numbers").next();
    let value_position = n
        .all("property")
        .find(|p| p.arg(1) == "Value")
        .map(|p| xy(p, "at"));
    json!({"lib":n.arg(1),"description":prop(n,"Description"),"keywords":prop(n,"ki_keywords"),"ki_fp_filters":prop(n,"ki_fp_filters"),"footprint":prop(n,"Footprint"),"power":n.all("power").next().is_some(),"prefix":catalog::prefix(prop(n,"Reference")),"value":prop(n,"Value"),"art":art,"pins":pins,"show_pin_names":!pin_names.is_some_and(hidden_display),"show_pin_numbers":!pin_numbers.is_some_and(hidden_display),"pin_name_offset":pin_names.map_or(0.0, |p| num(p.field("offset"))),"value_position":value_position})
}
// Old projects cached the same geometry with unnamed passive pins.
fn compatible(existing: &Node, def: &Node) -> bool {
    let mut old = definition(existing);
    let current = definition(def);
    for (i, pin) in old["pins"].as_array_mut().unwrap().iter_mut().enumerate() {
        if pin["name"] == "~" && def.arg(1).starts_with("CircuitForge:") {
            pin["name"] = current["pins"][i]["name"].clone();
        }
    }
    old == current
}
pub(super) fn check_cache(src: &Node, lib: &str) -> Result<()> {
    let master = root(LIB)?;
    let built = master
        .all("symbol")
        .find(|s| s.arg(1) == lib)
        .context("unknown symbol")?;
    let mut cached = src
        .all("lib_symbols")
        .flat_map(|d| d.all("symbol"))
        .filter(|s| s.arg(1) == lib);
    ensure!(
        cached.next().is_some_and(|old| compatible(old, built)) && cached.next().is_none(),
        "conflicting cached definition"
    );
    Ok(())
}
pub fn library() -> Result<Vec<Value>> {
    root(LIB)?
        .all("symbol")
        .map(|n| {
            let mut d = definition(n);
            let (package, map) = layout::package(n.arg(1))?;
            d["footprint"] = json!(package);
            d["pin_to_pad"] = json!(
                map.iter()
                    .copied()
                    .collect::<std::collections::BTreeMap<_, _>>()
            );
            Ok(d)
        })
        .collect()
}
pub fn scene(s: &str) -> Result<Value> {
    let n = root(s)?;
    ensure!(n.tag() == "kicad_sch", "expected schematic");
    let mut symbols = vec![];
    let mut wires = vec![];
    let mut annotations = vec![];
    let mut defs = vec![];
    for v in &n.kids {
        match v.tag(){
            "lib_symbols"=>defs.extend(v.all("symbol").map(definition)),
            "symbol"=>symbols.push(json!({"id":v.field("uuid"),"lib":v.field("lib_id"),"ref":prop(v,"Reference"),"alternates":v.all("pin").filter(|p|!p.field("alternate").is_empty()).map(|p|(p.arg(1),p.field("alternate"))).collect::<std::collections::BTreeMap<_,_>>(),"value":prop(v,"Value"),"properties":component_fields(v),"footprint":prop(v,"Footprint"),"excluded":v.field("in_bom")=="no" || v.field("dnp")=="yes","value_si":value::normalize(v.field("lib_id"),Some(prop(v,"Value")),None,None).ok().and_then(|x|x.1),"xy":xy(v,"at"),"angle":angle(v),"mirror":v.field("mirror"),"unit":num(v.field("unit")),"locked":locked(v)||n.all("group").any(|g|g.s.contains(v.field("uuid")))})),
            "wire"|"bus"|"polyline"=>wires.push(json!({"id":v.field("uuid"),"kind":v.tag(),"points":points(v)})),
            "sheet"=>{
                annotations.push(json!({"kind":"sheet","id":v.field("uuid"),"xy":xy(v,"at"),"size":xy(v,"size"),"text":prop(v,"Sheetname"),"file":prop(v,"Sheetfile")}));
                annotations.extend(v.all("pin").map(|p|json!({"kind":"port","xy":xy(p,"at"),"text":p.arg(1)})));
            }
            "junction"=>annotations.push(json!({"kind":"junction","id":v.field("uuid"),"xy":xy(v,"at"),"text":""})),
            "label"|"global_label"|"hierarchical_label"|"text"|"no_connect"=>annotations.push(json!({"kind":v.tag(),"xy":xy(v,"at"),"text":v.arg(1)})),
            _=>()
        }
    }
    // Absolute pin connection points, so agents can wire without symbol math.
    let lib = library()?;
    for s in &mut symbols {
        let def = defs
            .iter()
            .chain(&lib)
            .find(|d| d["lib"] == s["lib"])
            .cloned()
            .unwrap_or(Value::Null);
        let unit = s["unit"].as_f64().unwrap_or(1.) as u64;
        let pins = def["pins"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|k| matches!(k["unit"].as_u64(), Some(0) | None) || k["unit"].as_u64() == Some(unit))
            .map(|k| {
                let p = pin_xy(s, [k["xy"][0].as_f64().unwrap_or(0.), k["xy"][1].as_f64().unwrap_or(0.)]);
                let alt=&s["alternates"][k["number"].as_str().unwrap_or_default()];
                let selected=k["alternates"].as_array().and_then(|list|list.iter().find(|a|a["name"]==*alt)).unwrap_or(k);
                json!({"number":k["number"],"name":selected["name"],"electrical_type":selected["electrical_type"],"xy":p,"xy_nm":p.map(|v|(v*1e6).round() as i64)})
            })
            .collect::<Vec<_>>();
        s["pins"] = json!(pins);
    }
    Ok(
        json!({"id":n.field("uuid"),"version":n.field("version"),"symbols":symbols,"wires":wires,"annotations":annotations,"defs":defs}),
    )
}
/// Library symbols with pin offsets in sheet nm for each placement angle.
/// A pin lands at placement xy + offset, so agents can wire new parts in one draft.
pub fn placeable() -> Result<Vec<Value>> {
    let mut lib = library()?;
    for d in &mut lib {
        offsets(d);
    }
    Ok(lib)
}
pub fn offsets(d: &mut Value) {
    let mut offsets = serde_json::Map::new();
    for angle in [0, 90, 180, 270] {
        let at = json!({"xy":[0.,0.],"angle":angle});
        let pins = d["pins"]
                .as_array()
                .unwrap()
                .iter()
                .map(|k| {
                    let p = pin_xy(&at, [k["xy"][0].as_f64().unwrap_or(0.), k["xy"][1].as_f64().unwrap_or(0.)]);
                    json!({"number":k["number"],"name":k["name"],"unit":k["unit"],"alternates":k["alternates"],"electrical_type":k["electrical_type"],"function": match k["name"].as_str() {
                        Some("A")=>"anode", Some("K")=>"cathode", Some("+")=>"positive", Some("-")=>"negative", _=>"terminal"
                    },"offset_nm":p.map(|v|(v*1e6).round() as i64)})
                })
                .collect::<Vec<_>>();
        offsets.insert(angle.to_string(), json!(pins));
    }
    let o = d.as_object_mut().unwrap();
    o.insert("pins_by_angle".into(), Value::Object(offsets));
}
/// Library pin coordinates (y up) to sheet coordinates (y down) for a placed symbol.
fn pin_xy(s: &Value, [mut x, mut y]: [f64; 2]) -> [f64; 2] {
    let a = -s["angle"].as_f64().unwrap_or(0.).to_radians();
    y = -y;
    match s["mirror"].as_str() {
        Some("x") => y = -y,
        Some("y") => x = -x,
        _ => (),
    }
    let [px, py] = [0, 1].map(|i| s["xy"][i].as_f64().unwrap_or(0.));
    let r = |v: f64| (v * 1e6).round() / 1e6;
    [
        r(px + x * a.cos() - y * a.sin()),
        r(py + x * a.sin() + y * a.cos()),
    ]
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetEdit {
    pub file: String,
    #[serde(default)]
    pub symbols: Vec<SymbolEdit>,
    #[serde(default)]
    pub wires: Vec<[[i64; 2]; 2]>,
    #[serde(default)]
    pub remove: Vec<String>,
    /// Explicit junctions. Each must join three or more wire endpoints in the
    /// result, with no wire passing through it, so a crossing is never joined.
    #[serde(default)]
    pub junctions: Vec<[i64; 2]>,
    /// Polylines planned after the edits above: saved and new wires are split
    /// where an end lands mid-wire and junctions added where three or more
    /// ends meet. Crossings stay apart.
    #[serde(default)]
    pub paths: Vec<Vec<[i64; 2]>>,
    /// Pin-to-pin connections such as R1.2 to D1.A, resolved against the
    /// edited sheet (including symbols placed in this edit) and planned like paths.
    #[serde(default)]
    pub connect: Vec<super::wiring::Link>,
    /// Pins to mark as intentionally unconnected, such as U1.5. Resolved like
    /// connect, after the edits above, and written as KiCad no_connect flags.
    #[serde(default)]
    pub no_connect: Vec<String>,
    /// Resolved no_connect positions; internal to the two-stage writer.
    #[serde(skip)]
    pub no_connect_at: Vec<[i64; 2]>,
    /// Local net labels anchored on pin ends, such as {pin: "U1.4", text: "SDA"}.
    /// Pins with the same label text join one net. Resolved like connect.
    #[serde(default)]
    pub labels: Vec<PinLabel>,
    /// Resolved label positions and angles; internal to the two-stage writer.
    #[serde(skip)]
    pub labels_at: Vec<([i64; 2], u16, String)>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinLabel {
    pub pin: String,
    pub text: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SymbolEdit {
    pub id: Option<String>,
    pub lib: String,
    pub reference: String,
    #[serde(default)]
    pub symbol_unit: Option<usize>,
    pub footprint: Option<String>,
    #[serde(default)]
    pub alternates: std::collections::BTreeMap<String, String>,
    pub value: Option<String>,
    pub value_si: Option<f64>,
    pub unit: Option<String>,
    #[serde(default)]
    pub properties: value::Properties,
    pub xy: [i64; 2],
    pub angle: u16,
}
impl SymbolEdit {
    pub fn checked(&self) -> Result<(String, value::Properties)> {
        let (text, _) = value::normalize(
            &self.lib,
            self.value.as_deref(),
            self.value_si,
            self.unit.as_deref(),
        )?;
        quoted(&text)?;
        Ok((text, value::properties(&self.properties)?))
    }
}
fn component_fields(v: &Node<'_>) -> value::Properties {
    v.all("property")
        .filter(|p| value::FIELDS.contains(&p.arg(1)) && !p.arg(2).is_empty())
        .map(|p| {
            (
                p.arg(1).into(),
                serde_json::from_str(p.kids[2].s).unwrap_or_else(|_| p.arg(2).into()),
            )
        })
        .collect()
}
fn hidden(fields: &value::Properties, xy: &str) -> Result<String> {
    let mut out = String::new();
    for (k, v) in fields {
        let text = quoted(v)?;
        out.push_str(&format!(
            r#" (property "{k}" {text} (at {xy} 0) (effects (font (size 1 1)) (hide yes)))"#
        ));
    }
    Ok(out)
}
fn quoted(v: &str) -> Result<String> {
    ensure!(
        v.len() <= 256 && !v.chars().any(char::is_control),
        "invalid symbol text"
    );
    Ok(serde_json::to_string(v)?)
}
fn identifier(id: &str) -> Result<()> {
    ensure!(
        id.len() == 36 && id.bytes().all(|x| x.is_ascii_hexdigit() || x == b'-'),
        "invalid UUID"
    );
    Ok(())
}
pub fn edit(
    s: &str,
    op: &SheetEdit,
    project: &str,
    is_root: bool,
    uuid: impl FnMut() -> Result<String>,
) -> Result<String> {
    edit_with(s, op, project, is_root, uuid, &Default::default(), |_| {
        anyhow::bail!("installed package required")
    })
}
pub fn edit_with(
    s: &str,
    op: &SheetEdit,
    project: &str,
    is_root: bool,
    mut uuid: impl FnMut() -> Result<String>,
    external: &std::collections::BTreeMap<String, String>,
    load: impl Fn(&str) -> Result<String>,
) -> Result<String> {
    let out = write(s, op, project, is_root, &mut uuid, external, &load)?;
    if op.paths.is_empty()
        && op.connect.is_empty()
        && op.no_connect.is_empty()
        && op.labels.is_empty()
    {
        return Ok(out);
    }
    let planned = plan_wires(&out, op)?;
    write(&out, &planned, project, is_root, &mut uuid, external, &load)
}

/// The wire, removal and junction edit that realises `op.paths` and
/// `op.connect` on an already edited sheet.
pub fn plan_wires(s: &str, op: &SheetEdit) -> Result<SheetEdit> {
    let n = root(s)?;
    let mut existing = vec![];
    for w in n.all("wire") {
        let p = w
            .all("pts")
            .flat_map(|p| p.all("xy"))
            .map(pos)
            .collect::<Result<Vec<_>>>()?;
        ensure!(p.len() == 2, "unsupported wire shape");
        existing.push((w.field("uuid").to_owned(), [p[0], p[1]]));
    }
    let have = n
        .all("junction")
        .map(|j| pos(j.all("at").next().context("missing junction position")?))
        .collect::<Result<HashSet<_>>>()?;
    let sheet = scene(s)?;
    let mut paths = op.paths.clone();
    paths.extend(super::wiring::paths(&sheet, &op.connect)?);
    let pins = sheet["symbols"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| {
            s["pins"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(move |p| {
                    let at: [i64; 2] = serde_json::from_value(p["xy_nm"].clone()).ok()?;
                    Some((
                        format!("{}.{}", s["ref"].as_str()?, p["number"].as_str()?),
                        at,
                    ))
                })
        })
        .collect::<Vec<_>>();
    let flagged = n
        .all("no_connect")
        .map(|v| pos(v.all("at").next().context("missing no_connect position")?))
        .collect::<Result<HashSet<_>>>()?;
    let mut no_connect_at = vec![];
    for name in &op.no_connect {
        let mut found = pins.iter().filter(|(p, _)| p == name);
        let (_, at) = found
            .next()
            .with_context(|| format!("unknown pin {name} for no_connect"))?;
        ensure!(
            found.next().is_none(),
            "ambiguous pin {name} for no_connect"
        );
        ensure!(
            !flagged.contains(at) && !no_connect_at.contains(at),
            "pin {name} is already marked no_connect"
        );
        no_connect_at.push(*at);
    }
    let mut labels_at = vec![];
    for label in &op.labels {
        let text = label.text.trim();
        ensure!(
            !text.is_empty()
                && text.len() <= 64
                && !text
                    .chars()
                    .any(|c| c.is_control() || c == '"' || c == '\\'),
            "invalid label text {:?}",
            label.text
        );
        let (owner, _) = label
            .pin
            .rsplit_once('.')
            .with_context(|| format!("label pin {} needs REF.PIN", label.pin))?;
        let mut found = pins.iter().filter(|(p, _)| *p == label.pin);
        let (_, at) = found
            .next()
            .with_context(|| format!("unknown pin {} for label", label.pin))?;
        ensure!(
            found.next().is_none(),
            "ambiguous pin {} for label",
            label.pin
        );
        ensure!(
            !no_connect_at.contains(at),
            "label on no_connect pin {}",
            label.pin
        );
        // Point the text away from the symbol body so it reads outward.
        let centre = sheet["symbols"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| s["ref"] == owner)
            .and_then(|s| {
                let xy = s["xy"].as_array()?;
                Some([0, 1].map(|i| (xy[i].as_f64().unwrap_or(0.) * 1e6).round() as i64))
            })
            .context("label owner not found")?;
        let [dx, dy] = [at[0] - centre[0], at[1] - centre[1]];
        let angle = if dx.abs() >= dy.abs() {
            if dx < 0 { 180 } else { 0 }
        } else if dy < 0 {
            90
        } else {
            270
        };
        labels_at.push((*at, angle, text.to_owned()));
    }
    let plan = if paths.is_empty() {
        Default::default()
    } else {
        super::wiring::plan(&existing, &have, &paths, &pins)?
    };
    for at in &no_connect_at {
        ensure!(
            !plan.add.iter().flatten().any(|p| p == at)
                && !existing.iter().flat_map(|(_, w)| w.iter()).any(|p| p == at),
            "a wire ends on a no_connect pin"
        );
    }
    Ok(SheetEdit {
        file: op.file.clone(),
        wires: plan.add,
        remove: plan.remove,
        junctions: plan.junctions,
        no_connect_at,
        labels_at,
        ..Default::default()
    })
}

fn write(
    s: &str,
    op: &SheetEdit,
    project: &str,
    is_root: bool,
    uuid: &mut dyn FnMut() -> Result<String>,
    external: &std::collections::BTreeMap<String, String>,
    load: &dyn Fn(&str) -> Result<String>,
) -> Result<String> {
    let n = root(s)?;
    ensure!(
        n.tag() == "kicad_sch"
            && matches!(
                n.field("version"),
                "20250114" | "20231120" | "20260101" | "20260306"
            ),
        "unsupported schematic revision"
    );
    let lib = root(LIB)?;
    let defs = n
        .all("lib_symbols")
        .next()
        .context("missing library cache")?;
    let mut added = HashSet::new();
    let mut refs = std::collections::HashMap::new();
    let mut used = HashSet::new();
    for v in n.all("symbol") {
        let r = prop(v, "Reference");
        refs.insert(r, (v.field("lib_id"), prop(v, "Value").to_owned()));
        used.insert((r, v.field("unit").parse::<usize>().unwrap_or(1)));
    }
    let mut patches = vec![];
    let mut extra = String::new();
    let mut touched = HashSet::new();
    let find = |id: &str| -> Result<&Node<'_>> {
        identifier(id)?;
        let mut it = n.kids.iter().filter(|v| v.field("uuid") == id);
        let v = it.next().context("unknown schematic item")?;
        ensure!(
            it.next().is_none() && !locked(v) && !n.all("group").any(|g| g.s.contains(id)),
            "ambiguous or protected schematic item"
        );
        Ok(v)
    };
    let mut unjoined = vec![];
    let mut unflagged = 0;
    for id in &op.remove {
        let v = find(id)?;
        ensure!(
            matches!(
                v.tag(),
                "symbol" | "wire" | "junction" | "no_connect" | "label"
            ) && touched.insert(id),
            "invalid removal"
        );
        if v.tag() == "junction" {
            unjoined.push(pos(v
                .all("at")
                .next()
                .context("missing junction position")?)?);
        }
        if matches!(v.tag(), "no_connect" | "label") {
            unflagged += 1;
        }
        patches.push((v.r.clone(), String::new()));
    }
    for a in &op.symbols {
        let (text, mut fields) = a
            .checked()
            .map_err(|e| anyhow::anyhow!("{}: {e}", a.reference))?;
        if let Some(name) = &a.footprint {
            let def = if a.lib.starts_with("CircuitForge:") {
                let master = lib
                    .all("symbol")
                    .find(|n| n.arg(1) == a.lib)
                    .context("unknown built-in")?;
                if let Some(saved) = defs.all("symbol").find(|n| n.arg(1) == a.lib) {
                    ensure!(compatible(saved, master), "conflicting cached definition");
                }
                definition(master)
            } else if let Some(src) = external.get(&a.lib) {
                definition(&root(src)?)
            } else {
                definition(
                    defs.all("symbol")
                        .find(|n| n.arg(1) == a.lib)
                        .context("unknown cached symbol")?,
                )
            };
            packages::verify(&def, name, &load(name)?)
                .with_context(|| format!("{} package {}", a.reference, name))?;
        }
        let xy = point(a.xy)?;
        let angle = a.angle;
        ensure!(
            matches!(angle, 0 | 90 | 180 | 270),
            "invalid schematic angle"
        );
        if let Some(id) = &a.id {
            ensure!(
                a.symbol_unit.is_none() && a.alternates.is_empty(),
                "unit and alternate functions are placement options only"
            );
            let v = find(id)?;
            ensure!(
                v.tag() == "symbol"
                    && touched.insert(id)
                    && v.field("lib_id") == a.lib
                    && prop(v, "Reference") == a.reference,
                "invalid symbol target"
            );
            let at = v.all("at").next().context("missing symbol position")?;
            let old = pos(at)?;
            patches.push((at.r.clone(), format!("(at {xy} {angle})")));
            let mut value_found = false;
            if let Some(name) = &a.footprint {
                let mut existing = v.all("property").filter(|p| p.arg(1) == "Footprint");
                let field = existing.next().context("missing footprint field")?;
                ensure!(existing.next().is_none(), "duplicate footprint field");
                patches.push((
                    field
                        .kids
                        .get(2)
                        .context("invalid footprint field")?
                        .r
                        .clone(),
                    quoted(name)?,
                ));
            }
            for p in v.all("property") {
                if let Some(field) = fields.remove(p.arg(1)) {
                    patches.push((
                        p.kids.get(2).context("missing property text")?.r.clone(),
                        quoted(&field)?,
                    ));
                }
                if p.arg(1) == "Value" {
                    value_found = true;
                    if p.arg(2) != text {
                        patches.push((
                            p.kids.get(2).context("missing value")?.r.clone(),
                            quoted(&text)?,
                        ));
                    }
                }
                if old != a.xy
                    && let Some(q) = p.all("at").next()
                {
                    let [x, y] = pos(q)?;
                    patches.push((
                        q.kids[1].r.start..q.kids[2].r.end,
                        point([x - old[0] + a.xy[0], y - old[1] + a.xy[1]])?,
                    ));
                }
            }
            if !fields.is_empty() {
                patches.push((at.r.end..at.r.end, hidden(&fields, &xy)?));
            }
            ensure!(value_found, "missing value property");
        } else {
            ensure!(is_root, "place new symbols on the root sheet");
            let installed = external.get(&a.lib).map(|src| root(src)).transpose()?;
            let def = lib
                .all("symbol")
                .find(|v| v.arg(1) == a.lib)
                .or(installed.as_ref())
                .context("unknown library symbol")?;
            let unit = a.symbol_unit.unwrap_or(1);
            let units = def
                .all("symbol")
                .filter_map(catalog::group)
                .max()
                .unwrap_or(1)
                .max(1);
            ensure!((1..=units).contains(&unit), "invalid unit for {}", a.lib);
            ensure!(
                a.lib == def.arg(1)
                    && !a.lib.contains(['"', '\\'])
                    && a.reference
                        .chars()
                        .all(|x| x.is_ascii_alphanumeric() || "#_".contains(x)),
                "invalid symbol identifier"
            );
            let power = def.all("power").next().is_some();
            ensure!(
                !power || prop(def, "Value") == text,
                "power symbol value must match its global net"
            );
            if let Some(existing) = defs.all("symbol").find(|v| v.arg(1) == a.lib) {
                ensure!(compatible(existing, def), "conflicting cached definition");
            } else if added.insert(&a.lib) {
                let end = defs.r.end - 1;
                patches.push((end..end, format!("\n{}", def.s)));
            }
            let r = &a.reference;
            ensure!(
                r.strip_prefix(catalog::prefix(prop(def, "Reference")))
                    .is_some_and(|num| num.parse::<u32>().is_ok_and(|v| v > 0)
                        && num.bytes().all(|x| x.is_ascii_digit()))
                    && used.insert((r.as_str(), unit))
                    && refs
                        .get(r.as_str())
                        .is_none_or(|(lib, value)| units > 1 && *lib == a.lib && *value == text),
                "invalid or duplicate reference"
            );
            refs.insert(r.as_str(), (a.lib.as_str(), text.clone()));
            let root_id = n.field("uuid");
            identifier(root_id)?;
            let id = uuid()?;
            let value = quoted(&text)?;
            let fields = hidden(&fields, &xy)?;
            let footprint = if let Some(selected) = &a.footprint {
                selected.as_str()
            } else if installed.is_some() {
                prop(def, "Footprint")
            } else {
                layout::package(&a.lib)?.0
            };
            let bom = if power || def.field("in_bom") == "no" {
                "no"
            } else {
                "yes"
            };
            let board = if power || def.field("on_board") == "no" {
                "no"
            } else {
                "yes"
            };
            let project = quoted(project)?;
            let [x, y] = a.xy;
            let count = def.all("symbol").flat_map(|s| s.all("pin")).count() as i64;
            let spacing = (count * 1_270_000 + 2_540_000).max(3_810_000);
            let hide_ref = if power { " (hide yes)" } else { "" };
            let (top, bottom) = if installed.is_some() {
                let label = |key: &str, dy: i64| -> Result<String> {
                    if let Some(field) = def
                        .all("property")
                        .find(|p| p.arg(1) == key && p.all("at").next().is_some())
                    {
                        let offset = pin_xy(
                            &json!({"angle":angle}),
                            field.all("at").next().map(pair).unwrap_or_default(),
                        );
                        point([
                            x + (offset[0] * 1e6).round() as i64,
                            y + (offset[1] * 1e6).round() as i64,
                        ])
                    } else {
                        point([x, y + dy])
                    }
                };
                (label("Reference", -3_810_000)?, label("Value", 3_810_000)?)
            } else if angle == 90 || angle == 270 {
                (
                    point([x + spacing, y - 1_270_000])?,
                    point([x + spacing, y + 1_270_000])?,
                )
            } else {
                (point([x, y - spacing])?, point([x, y + spacing])?)
            };
            let mut pins = String::new();
            let mut remaining = a.alternates.clone();
            for pin in def
                .all("symbol")
                .filter(|sub| catalog::group(sub).is_some_and(|u| u == 0 || u == unit))
                .flat_map(|sub| sub.all("pin"))
            {
                let number = pin.field("number");
                let alt = if let Some(name) = remaining.remove(number) {
                    ensure!(
                        pin.all("alternate").any(|alt| alt.arg(1) == name),
                        "unknown alternate function for pin {number}"
                    );
                    format!(" (alternate {})", quoted(&name)?)
                } else {
                    String::new()
                };
                pins.push_str(&format!(r#"(pin "{}"{alt} (uuid "{}"))"#, number, uuid()?));
            }
            ensure!(
                remaining.is_empty(),
                "unknown alternate pin for selected unit"
            );
            extra.push_str(&format!(
                r#"
 (symbol (lib_id "{}") (at {xy} {angle}) (unit {unit}) (in_bom {bom}) (on_board {board}) (uuid "{id}")
 (property "Reference" "{r}" (at {top} 0) (effects (font (size 1 1)){hide_ref}))
 (property "Value" {value} (at {bottom} 0) (effects (font (size 1 1))))
 (property "Footprint" "{footprint}" (at {xy} 0) (effects (font (size 1 1)) (hide yes)))
 {fields} {pins}
 (instances (project {project} (path "/{root_id}" (reference "{r}") (unit {unit})))))"#,
                a.lib
            ));
        }
    }
    for &[a, b] in &op.wires {
        ensure!(a != b, "zero length wire");
        extra.push_str(&format!(
            "\n (wire (pts (xy {}) (xy {})) (stroke (width 0) (type default)) (uuid \"{}\"))",
            point(a)?,
            point(b)?,
            uuid()?
        ));
    }
    let mut placed = n
        .all("junction")
        .filter(|j| !op.remove.iter().any(|id| id == j.field("uuid")))
        .map(|j| pos(j.all("at").next().context("missing junction position")?))
        .collect::<Result<HashSet<_>>>()?;
    for &j in &op.junctions {
        ensure!(placed.insert(j), "duplicate junction");
        extra.push_str(&format!(
            "\n (junction (at {}) (diameter 0) (color 0 0 0 0) (uuid \"{}\"))",
            point(j)?,
            uuid()?
        ));
    }
    for &at in &op.no_connect_at {
        extra.push_str(&format!(
            "\n (no_connect (at {}) (uuid \"{}\"))",
            point(at)?,
            uuid()?
        ));
    }
    for (at, angle, text) in &op.labels_at {
        let justify = if matches!(angle, 180 | 270) {
            "right"
        } else {
            "left"
        };
        extra.push_str(&format!(
            "\n (label {} (at {} {angle}) (effects (font (size 1.27 1.27)) (justify {justify} bottom)) (uuid \"{}\"))",
            quoted(text)?,
            point(*at)?,
            uuid()?
        ));
    }
    let end = n.r.end - 1;
    patches.push((end..end, extra));
    let out = apply(s, patches)?;
    let parsed = root(&out)?;
    ensure!(
        parsed.all("symbol").count() + parsed.all("wire").count() + op.remove.len()
            - unjoined.len()
            - unflagged
            == n.all("symbol").count()
                + n.all("wire").count()
                + op.wires.len()
                + op.symbols.iter().filter(|a| a.id.is_none()).count()
            && parsed.all("junction").count() + unjoined.len()
                == n.all("junction").count() + op.junctions.len()
            && parsed.all("no_connect").count() + parsed.all("label").count() + unflagged
                == n.all("no_connect").count()
                    + n.all("label").count()
                    + op.no_connect_at.len()
                    + op.labels_at.len(),
        "schematic readback failed"
    );
    if op.junctions.is_empty() && unjoined.is_empty() {
        return Ok(out);
    }
    let segments = parsed
        .all("wire")
        .map(|w| {
            let p = w
                .all("pts")
                .flat_map(|p| p.all("xy"))
                .map(pos)
                .collect::<Result<Vec<_>>>()?;
            ensure!(p.len() == 2, "unsupported wire shape");
            Ok([p[0], p[1]])
        })
        .collect::<Result<Vec<_>>>()?;
    for &j in &op.junctions {
        let ends = segments.iter().flatten().filter(|&&p| p == j).count();
        ensure!(
            ends >= 3 && !segments.iter().any(|&[a, b]| interior(a, b, j)),
            "junction must join three or more wire ends and no crossing"
        );
    }
    // A removed junction must not still be needed. Coincident ends connect
    // without one, so connectivity only changes where a wire passes through.
    for &j in &unjoined {
        let ends = segments.iter().flatten().filter(|&&p| p == j).count();
        ensure!(
            ends < 3 && !segments.iter().any(|&[a, b]| interior(a, b, j)) && !placed.contains(&j),
            "junction still joins wires"
        );
    }
    Ok(out)
}

/// True when `p` lies strictly between the ends of an axis-aligned or
/// diagonal segment. KiCad joins such a point only through a junction.
pub fn interior(a: [i64; 2], b: [i64; 2], p: [i64; 2]) -> bool {
    let cross = (b[0] - a[0]) as i128 * (p[1] - a[1]) as i128
        - (b[1] - a[1]) as i128 * (p[0] - a[0]) as i128;
    let between = |i: usize| a[i].min(b[i]) <= p[i] && p[i] <= a[i].max(b[i]);
    cross == 0 && between(0) && between(1) && p != a && p != b
}
