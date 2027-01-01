//! Schematic scenes and token-level changes to saved sheets.
use super::{edit::*, *};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
mod arrange;
mod dress;
mod neat;
mod pins;
mod rails;
pub use neat::{Group, crowded_text, grouping};
pub use pins::{PinType, changed_types, placed_symbols};
pub use rails::{Rail, repeated_power};
const LIB: &str = include_str!("library.kicad_sym");
pub(super) fn prop<'a>(n: &Node<'a>, key: &str) -> &'a str {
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
fn angle_of(at: &Node) -> f64 {
    num(at.arg(3)).rem_euclid(360.)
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
/// Power symbols and flags, whose references start with "#", have no footprint.
pub(super) fn is_power(n: &Node) -> bool {
    prop(n, "Reference").starts_with('#')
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
    json!({"lib":n.arg(1),"description":prop(n,"Description"),"keywords":prop(n,"ki_keywords"),"ki_fp_filters":prop(n,"ki_fp_filters"),"footprint":prop(n,"Footprint"),"power":n.all("power").next().is_some(),"prefix":catalog::prefix(prop(n,"Reference")),"value":prop(n,"Value"),"art":art,"pins":pins,"show_pin_names":!pin_names.is_some_and(hidden_display),"show_pin_numbers":!pin_numbers.is_some_and(hidden_display),"pin_name_offset":pin_names.and_then(|p| p.all("offset").next()).map_or(0.508, |p| num(p.arg(1))),"value_position":value_position})
}
// Old projects cached the same geometry with unnamed passive pins. The electrical
// type of a pin may be changed in a project.
fn compatible(existing: &Node, def: &Node) -> bool {
    let mut old = definition(existing);
    let current = definition(def);
    for (i, pin) in old["pins"].as_array_mut().unwrap().iter_mut().enumerate() {
        if pin["name"] == "~" && def.arg(1).starts_with("CircuitForge:") {
            pin["name"] = current["pins"][i]["name"].clone();
        }
        if !current["pins"][i].is_null() {
            pin["electrical_type"] = current["pins"][i]["electrical_type"].clone();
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
/// Text alignment and size as KiCad stores them.
fn style(n: &Node) -> (Vec<String>, f64) {
    let justify = n
        .all("effects")
        .flat_map(|e| e.all("justify"))
        .flat_map(|j| j.kids.iter().skip(1))
        .map(|k| k.s.to_owned())
        .collect();
    let size = n
        .all("effects")
        .flat_map(|e| e.all("font"))
        .flat_map(|f| f.all("size"))
        .map(|s| num(s.arg(1)))
        .find(|v| *v > 0.)
        .unwrap_or(1.27);
    (justify, size)
}
/// Visible text fields of a symbol where the sheet stores them.
fn fields_drawn(v: &Node) -> Vec<Value> {
    v.all("property")
        .filter(|p| !hidden_display(p) && !p.arg(2).is_empty())
        .map(|p| {
            let (justify, size) = style(p);
            json!({"name":p.arg(1),"text":p.arg(2),"xy":xy(p,"at"),"angle":angle(p),"justify":justify,"size":size})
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
            "symbol"=>symbols.push(json!({"id":v.field("uuid"),"lib":v.field("lib_id"),"ref":prop(v,"Reference"),"alternates":v.all("pin").filter(|p|!p.field("alternate").is_empty()).map(|p|(p.arg(1),p.field("alternate"))).collect::<std::collections::BTreeMap<_,_>>(),"value":prop(v,"Value"),"properties":component_fields(v),"footprint":prop(v,"Footprint"),"fields":fields_drawn(v),"excluded":v.field("in_bom")=="no" || v.field("dnp")=="yes","value_si":value::normalize(v.field("lib_id"),Some(prop(v,"Value")),None,None).ok().and_then(|x|x.1),"xy":xy(v,"at"),"angle":angle(v),"mirror":v.field("mirror"),"unit":num(v.field("unit")),"locked":locked(v)||n.all("group").any(|g|g.s.contains(v.field("uuid")))})),
            "wire"|"bus"|"polyline"=>wires.push(json!({"id":v.field("uuid"),"kind":v.tag(),"points":points(v)})),
            "sheet"=>{
                annotations.push(json!({"kind":"sheet","id":v.field("uuid"),"xy":xy(v,"at"),"size":xy(v,"size"),"text":prop(v,"Sheetname"),"file":prop(v,"Sheetfile")}));
                annotations.extend(v.all("pin").map(|p|json!({"kind":"port","xy":xy(p,"at"),"angle":angle(p),"text":p.arg(1)})));
            }
            "rectangle"=>{
                let (a,b)=(xy(v,"start"),xy(v,"end"));
                annotations.push(json!({"kind":"frame","id":v.field("uuid"),"xy":[a[0].min(b[0]),a[1].min(b[1])],"size":[(a[0]-b[0]).abs(),(a[1]-b[1]).abs()],"text":""}));
            }
            "junction"=>annotations.push(json!({"kind":"junction","id":v.field("uuid"),"xy":xy(v,"at"),"text":""})),
            "label"|"global_label"|"hierarchical_label"|"text"|"no_connect"=>{let (justify,size)=style(v);annotations.push(json!({"kind":v.tag(),"xy":xy(v,"at"),"text":v.arg(1),"angle":angle(v),"justify":justify,"size":size,"shape":v.field("shape")}))},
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
        json!({"id":n.field("uuid"),"version":n.field("version"),"paper":super::page::paper(&n),"symbols":symbols,"wires":wires,"annotations":annotations,"defs":defs}),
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

/// Box around the body and the pins of one unit, relative to the symbol, and how
/// many pins leave the body to the left, right, top and bottom.
struct Extent {
    all: [[f64; 2]; 2],
    body: [[f64; 2]; 2],
    pins: [Vec<[f64; 2]>; 4],
}
fn extent(def: &Value, symbol: &Value, unit: u64) -> Option<Extent> {
    let on_unit = |k: &&Value| matches!(k["unit"].as_u64(), Some(0) | None) || k["unit"] == unit;
    let place = |v: &Value| pin_xy(symbol, [0, 1].map(|i| v[i].as_f64().unwrap_or(0.)));
    let grow = |b: &mut [[f64; 2]; 2], p: [f64; 2], r: f64| {
        for i in 0..2 {
            b[0][i] = b[0][i].min(p[i] - r);
            b[1][i] = b[1][i].max(p[i] + r);
        }
    };
    let none = [[f64::MAX; 2], [f64::MIN; 2]];
    let mut body = none;
    for g in def["art"].as_array()?.iter().filter(on_unit) {
        for p in g["points"].as_array()? {
            grow(&mut body, place(p), g["radius"].as_f64().unwrap_or(0.));
        }
    }
    let ends: Vec<_> = def["pins"]
        .as_array()?
        .iter()
        .filter(on_unit)
        .filter(|k| k["hidden"] != true)
        .map(|k| place(&k["xy"]))
        .collect();
    let mut all = body;
    for p in &ends {
        grow(&mut all, *p, 0.);
    }
    if body == none {
        body = all;
    }
    if all == none {
        return None;
    }
    let mut pins: [Vec<[f64; 2]>; 4] = Default::default();
    for p in ends {
        let out = [
            body[0][0] - p[0],
            p[0] - body[1][0],
            body[0][1] - p[1],
            p[1] - body[1][1],
        ];
        let side = (0..4)
            .max_by(|a, b| out[*a].total_cmp(&out[*b]))
            .unwrap_or(0);
        if out[side] > 0. {
            pins[side].push(p);
        }
    }
    Some(Extent { all, body, pins })
}
/// Free places for the reference and the value of a new symbol, clear of its
/// body and pins, with their alignment as seen on the sheet: 0 centred, 1 to the
/// right of the point, -1 to the left of it.
fn field_spots(e: &Extent) -> ([[f64; 2]; 2], i8) {
    const GAP: f64 = 1.27;
    const LINE: f64 = 1.778;
    let [lo, hi] = e.body;
    let mid = |i: usize| ((lo[i] + hi[i]) / 2. / GAP).round() * GAP;
    let free = |side: usize| e.pins[side].is_empty();
    match (free(2), free(3), free(1), free(0)) {
        (true, true, ..) => ([[mid(0), lo[1] - GAP], [mid(0), hi[1] + GAP]], 0),
        (true, ..) => ([[mid(0), lo[1] - GAP - LINE], [mid(0), lo[1] - GAP]], 0),
        (_, true, ..) => ([[mid(0), hi[1] + GAP], [mid(0), hi[1] + GAP + LINE]], 0),
        (_, _, true, _) => (
            [
                [hi[0] + GAP, mid(1) - LINE / 2.],
                [hi[0] + GAP, mid(1) + LINE / 2.],
            ],
            1,
        ),
        (_, _, _, true) => (
            [
                [lo[0] - GAP, mid(1) - LINE / 2.],
                [lo[0] - GAP, mid(1) + LINE / 2.],
            ],
            -1,
        ),
        // Pins on every side: beside the last pin on top.
        _ => {
            let x = e.pins[2].iter().map(|p| p[0]).fold(f64::MIN, f64::max) + GAP;
            ([[x, lo[1] - GAP - LINE], [x, lo[1] - GAP]], 1)
        }
    }
}
/// Points, text angle and alignment for the reference and value of a symbol.
/// KiCad turns field text with the symbol, so quarter turns are undone and the
/// text always reads from left to right.
fn field_text(
    def: &Node,
    pose: &Value,
    unit: usize,
    at: [i64; 2],
) -> Result<([String; 2], u16, &'static str)> {
    let saved = |key: &str, dy: f64| {
        def.all("property")
            .find(|p| p.arg(1) == key && p.all("at").next().is_some())
            .map_or([0., dy], |p| pin_xy(pose, xy(p, "at")))
    };
    let power = def.all("power").next().is_some();
    let value = saved("Value", 3.81);
    let (spots, side) = match extent(&definition(def), pose, unit as u64) {
        Some(e) if !power => field_spots(&e),
        // A power symbol that lies on its side has its name beyond its tip.
        _ if power && value[0].abs() > value[1].abs() => {
            let to = value[0].signum();
            ([[to * 3.048, 0.]; 2], to as i8)
        }
        _ => ([saved("Reference", -3.81), saved("Value", 3.81)], 0),
    };
    let (turn, justify) = turned_text(pose, side);
    let [a, b] = spots.map(|p| point([0, 1].map(|i| at[i] + (p[i] * 1e6).round() as i64)));
    Ok(([a?, b?], turn, justify))
}
/// The stored angle and alignment of field text that reads from left to right.
fn turned_text(pose: &Value, side: i8) -> (u16, &'static str) {
    let quarter = pose["angle"].as_f64().unwrap_or(0.).rem_euclid(180.) == 90.;
    let along = pin_xy(pose, if quarter { [0., 1.] } else { [1., 0.] })[0];
    let justify = match (side, along < 0.) {
        (0, _) => "",
        (1, false) | (-1, true) => " (justify left)",
        _ => " (justify right)",
    };
    (if quarter { 90 } else { 0 }, justify)
}
/// Boxes in millimetres around everything drawn on a sheet, with its text.
pub(super) fn areas(s: &str) -> Result<Vec<[[f64; 2]; 2]>> {
    let sheet = scene(s)?;
    let list = |v: &Value, key: &str| v[key].as_array().cloned().unwrap_or_default();
    let at = |v: &Value| [0, 1].map(|i| v[i].as_f64().unwrap_or(0.));
    let around = |points: &[[f64; 2]]| {
        let edge =
            |i: usize, f: fn(f64, f64) -> f64, from: f64| points.iter().map(|p| p[i]).fold(from, f);
        [
            [0, 1].map(|i| edge(i, f64::min, f64::MAX)),
            [0, 1].map(|i| edge(i, f64::max, f64::MIN)),
        ]
    };
    // About the size KiCad draws: a letter is a little narrower than it is high.
    let words = |v: &Value, turn: f64| {
        let size = v["size"].as_f64().unwrap_or(1.27);
        let text = v["text"].as_str().unwrap_or_default();
        let long = text.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f64 * size;
        let has = |side: &str| list(v, "justify").iter().any(|j| j == side);
        let (from, to) = match (has("left"), has("right")) {
            (true, _) => (0., long),
            (_, true) => (-long, 0.),
            _ => (-long / 2., long / 2.),
        };
        let [x, y] = at(&v["xy"]);
        let (sin, cos) = (v["angle"].as_f64().unwrap_or(0.) + turn)
            .to_radians()
            .sin_cos();
        // Labels keep their reading direction, so take both ways along the line.
        // Plain text without a turn runs one way only.
        let plain = v["kind"] == "text" && cos == 1.;
        let back = if plain { 1. } else { -1. };
        let ends = [from, to, back * from, back * to].map(|d| [x + d * cos, y - d * sin]);
        around(&if text.is_empty() { [[x, y]; 4] } else { ends })
    };
    let mut out = vec![];
    for s in list(&sheet, "symbols") {
        let def = sheet["defs"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|d| d["lib"] == s["lib"]);
        let unit = s["unit"].as_f64().unwrap_or(1.) as u64;
        out.push(
            def.and_then(|d| extent(d, &s, unit))
                .map_or_else(|| around(&[at(&s["xy"])]), |e| e.all),
        );
        let turn = s["angle"].as_f64().unwrap_or(0.);
        out.extend(list(&s, "fields").iter().map(|f| words(f, turn)));
    }
    for w in list(&sheet, "wires") {
        let points: Vec<_> = list(&w, "points").iter().map(at).collect();
        if !points.is_empty() {
            out.push(around(&points));
        }
    }
    for a in list(&sheet, "annotations") {
        let p = at(&a["xy"]);
        out.push(if matches!(a["kind"].as_str(), Some("sheet" | "frame")) {
            let size = at(&a["size"]);
            around(&[p, [p[0] + size[0], p[1] + size[1]]])
        } else {
            words(&a, 0.)
        });
    }
    Ok(out)
}
/// Symbols from `refs` whose body or pins lie on another symbol. Such a sheet
/// passes ERC but is hard to read.
pub fn crowded(s: &str, refs: &HashSet<String>) -> Result<Vec<Value>> {
    let sheet = scene(s)?;
    let empty = vec![];
    let symbols = sheet["symbols"].as_array().unwrap_or(&empty);
    let boxes: Vec<_> = symbols
        .iter()
        .map(|s| {
            let def = sheet["defs"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|d| d["lib"] == s["lib"])?;
            Some(extent(def, s, s["unit"].as_f64().unwrap_or(1.) as u64)?.all)
        })
        .collect();
    let name = |i: usize| symbols[i]["ref"].as_str().unwrap_or_default();
    let mut out = vec![];
    for i in 0..symbols.len() {
        for j in 0..i {
            let (Some(a), Some(b)) = (boxes[i], boxes[j]) else {
                continue;
            };
            if !refs.contains(name(i)) && !refs.contains(name(j)) {
                continue;
            }
            let by = [0, 1].map(|k| a[1][k].min(b[1][k]) - a[0][k].max(b[0][k]));
            if by.iter().all(|v| *v > 0.1) {
                let axis = usize::from(by[1] < by[0]);
                out.push(json!({"symbols":[name(j),name(i)],"overlap_mm":by.map(|v|(v*100.).round()/100.),"message":format!("{} and {} overlap on the sheet. Move one of them at least {:.2} mm {}", name(j), name(i), ((by[axis] + 2.54) / 1.27).ceil() * 1.27, ["sideways","up or down"][axis])}));
            }
        }
    }
    Ok(out)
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
    /// One wire with one power symbol or label for a row of pins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rails: Vec<Rail>,
    /// Another electrical type for pins, such as {pin: "U1.3", type: "passive"}.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pin_types: Vec<PinType>,
    /// Titled frames around the parts of one function.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
    /// Resolved label positions and angles; internal to the two-stage writer.
    #[serde(skip)]
    pub labels_at: Vec<([i64; 2], u16, String)>,
    /// The same for flags, which are global labels.
    #[serde(skip)]
    pub flags_at: Vec<([i64; 2], u16, String)>,
    /// Line up all blocks of the sheet and the parts in them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrange: Option<bool>,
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
    /// The user chose a package outside the symbol's footprint filters.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub any_package: bool,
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
    let id = root(s)?.field("uuid").to_owned();
    let path = is_root.then(|| format!("/{id}"));
    edit_with(
        s,
        op,
        project,
        path.as_deref(),
        uuid,
        &Default::default(),
        |_| anyhow::bail!("installed package required"),
    )
}
/// `path` is where new symbols of this sheet belong, "/root" or "/root/sheet".
pub fn edit_with(
    s: &str,
    op: &SheetEdit,
    project: &str,
    path: Option<&str>,
    uuid: impl FnMut() -> Result<String>,
    external: &std::collections::BTreeMap<String, String>,
    load: impl Fn(&str) -> Result<String>,
) -> Result<String> {
    let out = draw(s, op, project, path, uuid, external, load)?;
    pins::set_types(&out, &op.pin_types)
}
fn draw(
    s: &str,
    op: &SheetEdit,
    project: &str,
    path: Option<&str>,
    mut uuid: impl FnMut() -> Result<String>,
    external: &std::collections::BTreeMap<String, String>,
    load: impl Fn(&str) -> Result<String>,
) -> Result<String> {
    // Flags and power symbols join by name on every sheet. Use them only where the
    // design is one new sheet, so that no saved net gets another name.
    let dressed = op.arrange == Some(true) && {
        let n = root(s)?;
        n.all("symbol").next().is_none()
            && n.all("sheet").next().is_none()
            && path.is_some_and(|p| p.matches('/').count() == 1)
    };
    let mut out = write(s, op, project, path, &mut uuid, external, &load)?;
    if !(op.paths.is_empty()
        && op.connect.is_empty()
        && op.no_connect.is_empty()
        && op.labels.is_empty())
    {
        let mut planned = plan_wires(&out, op)?;
        if dressed {
            dress::dress(&scene(&out)?, &mut planned, &op.groups, external)?;
        }
        out = write(&out, &planned, project, path, &mut uuid, external, &load)?;
    }
    if !op.rails.is_empty() {
        // After the other wires, so that a rail finds free room beside them.
        let drawn = rails::draw(&scene(&out)?, &op.rails, external)?;
        let mut planned = plan_wires(
            &out,
            &SheetEdit {
                paths: drawn.paths,
                ..Default::default()
            },
        )?;
        planned.symbols = drawn.symbols;
        if dressed {
            planned.flags_at = drawn.labels;
        } else {
            planned.labels_at = drawn.labels;
        }
        out = write(&out, &planned, project, path, &mut uuid, external, &load)?;
    }
    let placed: HashSet<String> = op.symbols.iter().map(|s| s.reference.clone()).collect();
    if !placed.is_empty() {
        out = neat::tidy(&out, &placed)?;
    }
    if op.arrange == Some(true) {
        // The text finds its place once the parts stand apart, and then the blocks
        // are measured again with it.
        for _ in 0..2 {
            out = arrange::arrange(&out, &op.groups, project, &mut uuid)?;
            out = neat::tidy(&out, &parts_of(&out)?)?;
        }
        return Ok(out);
    }
    neat::frame(&out, &op.groups, &mut uuid)
}
fn parts_of(s: &str) -> Result<HashSet<String>> {
    Ok(root(s)?
        .all("symbol")
        .map(|v| prop(v, "Reference").to_owned())
        .collect())
}
/// Whether a sheet is still empty and every part of `op` belongs to a block, so that
/// it can be arranged without moving anything that somebody placed.
pub fn all_in_blocks(op: &SheetEdit) -> bool {
    op.symbols.len() > 1
        && op.symbols.iter().all(|s| {
            s.reference.starts_with('#') || op.groups.iter().any(|g| g.parts.contains(&s.reference))
        })
}
fn label_text(text: &str) -> Result<String> {
    let text = text.trim();
    ensure!(
        !text.is_empty()
            && text.len() <= 64
            && !text
                .chars()
                .any(|c| c.is_control() || c == '"' || c == '\\'),
        "invalid label text {text:?}"
    );
    Ok(text.to_owned())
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
        let text = label_text(&label.text)?;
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
        // Point the text away from the symbol body so it reads outward. A pin
        // of a power symbol lies on its centre, so its own direction counts.
        let symbol = sheet["symbols"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| s["ref"] == owner)
            .context("label owner not found")?;
        let number = &label.pin[owner.len() + 1..];
        let dir = rails::outward(&sheet, symbol, number).context("label pin not found")?;
        labels_at.push((*at, rails::reading(dir), text));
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

/// Every mistake in the values, packages and names of the parts of an edit, so
/// that one answer names them all. `fitting` lists packages for a symbol.
pub fn part_mistakes(
    s: &str,
    op: &SheetEdit,
    external: &std::collections::BTreeMap<String, String>,
    load: impl Fn(&str) -> Result<String>,
    fitting: impl Fn(&Value, &str) -> Vec<String>,
) -> Result<Vec<String>> {
    let (sheet, lib) = (root(s)?, root(LIB)?);
    let cached = sheet.all("lib_symbols").next();
    let mut out = vec![];
    for a in &op.symbols {
        if let Err(e) = a.checked() {
            out.push(format!("{}: {e}", a.reference));
        }
        let made;
        let node = if a.lib.starts_with("CircuitForge:") {
            lib.all("symbol").find(|n| n.arg(1) == a.lib)
        } else if let Some(src) = external.get(&a.lib) {
            made = root(src)?;
            Some(&made)
        } else {
            cached.and_then(|c| c.all("symbol").find(|n| n.arg(1) == a.lib))
        };
        // Unknown symbols are reported with the names that exist.
        let Some(node) = node else { continue };
        if let Some(name) = &a.footprint {
            let def = definition(node);
            if let Err(e) =
                load(name).and_then(|src| packages::verify_as(&def, name, &src, a.any_package))
            {
                let mut text = format!("{} package {name}: {e:#}", a.reference);
                let fit = fitting(&def, name);
                if !fit.is_empty() {
                    text += &format!(". Packages that fit: {}", fit.join(", "));
                }
                out.push(text);
            }
        }
        let prefix = catalog::prefix(prop(node, "Reference"));
        if a.id.is_none() && !numbered(&a.reference, prefix) {
            out.push(misnamed(&a.reference, &a.lib, prefix));
        }
    }
    Ok(out)
}
fn numbered(reference: &str, prefix: &str) -> bool {
    reference.strip_prefix(prefix).is_some_and(|num| {
        num.parse::<u32>().is_ok_and(|v| v > 0) && num.bytes().all(|x| x.is_ascii_digit())
    })
}
fn misnamed(reference: &str, lib: &str, prefix: &str) -> String {
    format!("invalid reference {reference}: {lib} parts are named {prefix}1, {prefix}2 and so on")
}

fn write(
    s: &str,
    op: &SheetEdit,
    project: &str,
    path: Option<&str>,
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
                "symbol" | "wire" | "junction" | "no_connect" | "label" | "global_label"
            ) && touched.insert(id),
            "invalid removal"
        );
        if v.tag() == "junction" {
            unjoined.push(pos(v
                .all("at")
                .next()
                .context("missing junction position")?)?);
        }
        if matches!(v.tag(), "no_connect" | "label" | "global_label") {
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
            packages::verify_as(&def, name, &load(name)?, a.any_package)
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
            // A turned symbol gets its name and value placed again.
            let cached = match v.field("lib_name") {
                "" => a.lib.as_str(),
                name => name,
            };
            let placed = defs
                .all("symbol")
                .find(|d| d.arg(1) == cached)
                .filter(|_| angle_of(at) != f64::from(angle))
                .map(|d| {
                    let pose = json!({"angle":angle,"mirror":v.field("mirror")});
                    field_text(d, &pose, v.field("unit").parse().unwrap_or(1), a.xy)
                })
                .transpose()?;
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
                let moved = placed.as_ref().filter(|_| !hidden_display(p)).and_then(
                    |(at, turn, justify)| match p.arg(1) {
                        "Reference" => Some((&at[0], turn, justify)),
                        "Value" => Some((&at[1], turn, justify)),
                        _ => None,
                    },
                );
                if let (Some((at, turn, justify)), Some(q)) = (moved, p.all("at").next()) {
                    patches.push((q.r.clone(), format!("(at {at} {turn})")));
                    for e in p.all("effects") {
                        for j in e.all("justify") {
                            patches.push((j.r.clone(), String::new()));
                        }
                        let end = e.r.end - 1;
                        patches.push((end..end, justify.to_string()));
                    }
                } else if old != a.xy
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
            let path = path.with_context(|| {
                format!(
                    "{} cannot go on this sheet: new symbols need the root sheet or a sheet used once directly below it",
                    a.reference
                )
            })?;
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
            let prefix = catalog::prefix(prop(def, "Reference"));
            ensure!(numbered(r, prefix), misnamed(r, &a.lib, prefix));
            if let Some((lib, value)) = refs.get(r.as_str()) {
                let free = (1u32..)
                    .map(|k| format!("{prefix}{k}"))
                    .find(|k| {
                        !refs.contains_key(k.as_str())
                            && op.symbols.iter().all(|s| s.reference != *k)
                    })
                    .unwrap_or_default();
                ensure!(
                    units > 1,
                    "duplicate reference {r}: this sheet already has {r}. The next free one is {free}. To change the existing part send its id"
                );
                ensure!(
                    *lib == a.lib && *value == text,
                    "duplicate reference {r}: units of one part need the same library symbol and value ({lib}, {value})"
                );
            }
            ensure!(
                used.insert((r.as_str(), unit)),
                "duplicate reference {r}: unit {unit} is already on the sheet. {} has {units} units",
                a.lib
            );
            refs.insert(r.as_str(), (a.lib.as_str(), text.clone()));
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
            let hide_ref = if power { " (hide yes)" } else { "" };
            let ([top, bottom], turn, justify) =
                field_text(def, &json!({"angle":angle}), unit, a.xy)?;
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
 (property "Reference" "{r}" (at {top} {turn}) (effects (font (size 1 1)){justify}{hide_ref}))
 (property "Value" {value} (at {bottom} {turn}) (effects (font (size 1 1)){justify}))
 (property "Footprint" "{footprint}" (at {xy} 0) (effects (font (size 1 1)) (hide yes)))
 {fields} {pins}
 (instances (project {project} (path "{path}" (reference "{r}") (unit {unit})))))"#,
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
    // A local label is a net of its own beside a flag or power symbol of that name.
    let global: HashSet<&str> = n
        .all("global_label")
        .map(|l| l.arg(1))
        .chain(
            n.all("symbol")
                .filter(|v| is_power(v))
                .map(|v| prop(v, "Value")),
        )
        .collect();
    let labels = op
        .labels_at
        .iter()
        .map(|l| (l, global.contains(l.2.as_str())));
    for ((at, angle, text), flag) in labels.chain(op.flags_at.iter().map(|l| (l, true))) {
        let justify = if matches!(angle, 180 | 270) {
            "right"
        } else {
            "left"
        };
        if flag {
            extra.push_str(&format!(
                "\n (global_label {} (shape input) (at {} {angle}) (effects (font (size 1.27 1.27)) (justify {justify})) (uuid \"{}\"))",
                quoted(text)?,
                point(*at)?,
                uuid()?
            ));
            continue;
        }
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
    let marks = |n: &Node| {
        ["no_connect", "label", "global_label"]
            .iter()
            .map(|k| n.all(k).count())
            .sum::<usize>()
    };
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
            && marks(&parsed) + unflagged
                == marks(&n) + op.flags_at.len() + op.no_connect_at.len() + op.labels_at.len(),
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
