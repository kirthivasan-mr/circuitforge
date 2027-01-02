use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::ops::Range;
mod scene;
pub use scene::{pads, scene};

struct Node<'a> {
    s: &'a str,
    r: Range<usize>,
    kids: Vec<Node<'a>>,
}
impl<'a> Node<'a> {
    // KiCad 10 stores names directly on pads and copper instead of a net table.
    fn named_nets(&self) -> bool {
        self.field("version") == "20260206"
    }
    fn net_names(&self) -> Vec<&'a str> {
        if !self.named_nets() {
            return self.all("net").map(|x| x.arg(x.kids.len() - 1)).collect();
        }
        self.all("footprint")
            .flat_map(|f| f.all("pad"))
            .chain(
                self.kids
                    .iter()
                    .filter(|v| matches!(v.tag(), "segment" | "via" | "zone" | "arc")),
            )
            .map(|p| p.field("net"))
            .filter(|s| !s.is_empty())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    fn net_token(&self, name: &str, kind: &str) -> Result<String> {
        ensure!(!name.is_empty(), "ambiguous or empty {kind} net");
        if self.named_nets() {
            ensure!(self.net_names().contains(&name), "unknown {kind} net");
            return Ok(serde_json::to_string(name)?);
        }
        let mut matches = self.all("net").filter(|n| n.arg(2) == name);
        let id = matches
            .next()
            .with_context(|| format!("unknown {kind} net"))?
            .arg(1)
            .parse::<u32>()?;
        ensure!(
            id > 0 && matches.next().is_none(),
            "ambiguous or empty {kind} net"
        );
        Ok(id.to_string())
    }
    fn tag(&self) -> &'a str {
        self.arg(0)
    }
    fn arg(&self, i: usize) -> &'a str {
        self.kids.get(i).map_or("", |x| x.s.trim_matches('"'))
    }
    fn all<'b>(&'b self, key: &'b str) -> impl Iterator<Item = &'b Node<'a>> {
        self.kids.iter().filter(move |n| n.tag() == key)
    }
    fn field(&self, key: &str) -> &'a str {
        self.all(key).next().map_or("", |n| n.arg(1))
    }
}
fn parse<'a>(s: &'a str, p: &mut usize, depth: u8) -> Result<Node<'a>> {
    ensure!(depth < 96, "nesting too deep");
    let b = s.as_bytes();
    let start = *p;
    let mut kids = vec![];
    match b.get(*p).context("unexpected EOF")? {
        b'(' => {
            *p += 1;
            loop {
                while b.get(*p).is_some_and(u8::is_ascii_whitespace) {
                    *p += 1
                }
                if b.get(*p) == Some(&b')') {
                    *p += 1;
                    break;
                }
                kids.push(parse(s, p, depth + 1)?);
            }
        }
        b'"' => {
            *p += 1;
            loop {
                let ch = *b.get(*p).context("unclosed string")?;
                *p += 1;
                if ch == b'"' {
                    break;
                }
                if ch == b'\\' {
                    *p += 1
                }
            }
        }
        _ => {
            while b
                .get(*p)
                .is_some_and(|c| !c.is_ascii_whitespace() && !b"()\"".contains(c))
            {
                *p += 1
            }
            ensure!(*p > start, "unexpected token")
        }
    }
    Ok(Node {
        s: &s[start..*p],
        r: start..*p,
        kids,
    })
}
/// Edits keep the exact text of KiCad 9 and 10 boards. Other formats can be read.
fn editable(n: &Node) -> Result<()> {
    ensure!(n.tag() == "kicad_pcb", "expected a KiCad board");
    let version = n.field("version");
    ensure!(
        matches!(version, "20241229" | "20260206"),
        "unsupported board version {version}: boards in {} KiCad format can only be viewed. In CircuitForge use Open project, then Upgrade a copy to KiCad 10, and edit that copy. Or open and save the board once in KiCad 10",
        if version < "20241229" {
            "an older"
        } else {
            "a different"
        }
    );
    Ok(())
}
fn root(s: &str) -> Result<Node<'_>> {
    let mut p = s.len() - s.trim_start().len();
    let n = parse(s, &mut p, 0)?;
    ensure!(s[p..].trim().is_empty(), "trailing data");
    Ok(n)
}
fn nm(v: &str) -> Result<i64> {
    let v = v.parse::<f64>()? * 1e6;
    ensure!(
        v.is_finite() && v.abs() < 2.1e9 && (v - v.round()).abs() < 0.00001,
        "unsupported coordinate"
    );
    Ok(v.round() as i64)
}
fn pos(n: &Node) -> Result<[i64; 2]> {
    Ok([nm(n.arg(1))?, nm(n.arg(2))?])
}
/// Turn a point counterclockwise as KiCad does, with y pointing down. Quarter
/// turns are exact.
fn turned([x, y]: [i64; 2], deg: f64) -> [i64; 2] {
    match deg.rem_euclid(360.) {
        0. => [x, y],
        90. => [y, -x],
        180. => [-x, -y],
        270. => [-y, x],
        a => {
            let (s, c) = a.to_radians().sin_cos();
            let [x, y] = [x as f64, y as f64];
            [
                (x * c + y * s).round() as i64,
                (y * c - x * s).round() as i64,
            ]
        }
    }
}
/// The angle of an `at` node in degrees.
fn degrees(at: &Node) -> Result<f64> {
    let a = match at.arg(3) {
        "" => 0.,
        text => text.parse::<f64>()?,
    };
    ensure!(a.is_finite() && a.abs() <= 360., "unsupported rotation");
    Ok(a)
}
fn has_outline(f: &Node) -> bool {
    f.kids.iter().any(|g| g.field("layer") == "Edge.Cuts")
}
fn locked(f: &Node) -> bool {
    f.all("locked").any(|n| n.arg(1) != "no") || f.kids.iter().any(|n| n.s == "locked")
}
fn arc_points(g: &Node, points: &mut Vec<[i64; 2]>) -> Result<bool> {
    let [a, b, c] =
        ["start", "mid", "end"].map(|key| g.all(key).next().context("arc point").and_then(pos));
    let (a, b, c) = (a?, b?, c?);
    points.extend([a, b, c]);
    let [bx, by] = [0, 1].map(|i| (b[i] - a[i]) as f64);
    let [cx, cy] = [0, 1].map(|i| (c[i] - a[i]) as f64);
    let det = 2. * (bx * cy - by * cx);
    if det.abs() < 1. {
        return Ok(false);
    }
    let b2 = bx * bx + by * by;
    let c2 = cx * cx + cy * cy;
    let ox = a[0] as f64 + (b2 * cy - c2 * by) / det;
    let oy = a[1] as f64 + (c2 * bx - b2 * cx) / det;
    let radius = (a[0] as f64 - ox).hypot(a[1] as f64 - oy);
    if radius > 1e11 {
        return Ok(false);
    }
    let angle = |p: [i64; 2]| (p[1] as f64 - oy).atan2(p[0] as f64 - ox);
    let sweep = |theta: f64| ((theta - angle(a)) * det.signum()).rem_euclid(std::f64::consts::TAU);
    for i in 0..4 {
        let theta = i as f64 * std::f64::consts::FRAC_PI_2;
        if sweep(theta) <= sweep(angle(c)) {
            points.push([
                (ox + radius * theta.cos()).round() as i64,
                (oy + radius * theta.sin()).round() as i64,
            ]);
        }
    }
    Ok(true)
}
/// Recognize footprint IDs derived from linked symbol UUIDs by the starter layout.
pub fn has_layout_ids(s: &str, uid: impl Fn(&str) -> String) -> Result<bool> {
    if !s.contains("(path") {
        return Ok(false);
    }
    let n = root(s)?;
    Ok(n.all("footprint").any(|f| {
        f.field("path")
            .rsplit('/')
            .next()
            .is_some_and(|id| id.len() == 36 && uid(id) == f.field("uuid"))
    }))
}
/// Corners of the square around a gr_circle, and its radius.
fn circle_bounds(g: &Node) -> Result<([i64; 2], [i64; 2], i64)> {
    let get = |key: &str| pos(g.all(key).next().context("circle point")?);
    let (c, e) = (get("center")?, get("end")?);
    let r = ((c[0] - e[0]) as f64).hypot((c[1] - e[1]) as f64).round() as i64;
    Ok((c.map(|v| v - r), c.map(|v| v + r), r))
}
pub fn inspect(s: &str) -> Result<Value> {
    let n = root(s)?;
    ensure!(n.tag() == "kicad_pcb", "expected board");
    let mut parts = vec![];
    for f in n.all("footprint") {
        let at = f.all("at").next().context("missing pose")?;
        let reference = f
            .all("property")
            .find(|p| p.arg(1) == "Reference")
            .map(|p| p.arg(2));
        let pads=f.all("pad").map(|p|json!({"number":p.arg(1),"id":p.field("uuid"),"net":p.all("net").next().map(|v|v.arg(v.kids.len()-1))})).collect::<Vec<_>>();
        parts.push(json!({"ref":reference,"id":f.field("uuid"),"library":f.arg(1),"layer":f.field("layer"),"locked":locked(f),"has_outline":has_outline(f),"grouped":n.all("group").any(|g|g.s.contains(f.field("uuid"))),"xy_nm":pos(at)?,"angle_deg":at.arg(3).parse::<f64>().unwrap_or(0.),"pads":pads}));
    }
    parts.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let layers = n
        .all("layers")
        .flat_map(|l| l.kids.iter().skip(1).map(|x| x.arg(1)))
        .collect::<Vec<_>>();
    let mut points = vec![];
    let mut complex = false;
    let mut curved = false;
    for g in n.kids.iter().filter(|g| g.field("layer") == "Edge.Cuts") {
        if matches!(g.tag(), "gr_rect" | "gr_line") {
            for v in ["start", "end"] {
                points.push(pos(g.all(v).next().context("edge point")?)?)
            }
        } else if g.tag() == "gr_arc" {
            curved = true;
            complex |= !arc_points(g, &mut points)?;
        } else if g.tag() == "gr_circle" {
            let (lo, hi, _) = circle_bounds(g)?;
            points.extend([lo, hi]);
        } else {
            complex = true
        }
    }
    let size = if points.is_empty() || complex {
        None
    } else {
        Some([0, 1].map(|i| {
            points.iter().map(|p| p[i]).max().unwrap() - points.iter().map(|p| p[i]).min().unwrap()
        }))
    };
    Ok(
        json!({"version":n.field("version"),"layers":layers,"edge_bbox_size_nm":size,"rounded_arc_extrema":curved,"footprints":parts,"tracks":n.all("segment").count()+n.all("arc").count(),"vias":n.all("via").count(),"zones":n.all("zone").count(),"nets":n.net_names()}),
    )
}
pub fn symbols(s: &str) -> Result<Value> {
    let n = root(s)?;
    ensure!(n.tag() == "kicad_sch", "expected schematic");
    Ok(
        json!({"sheets":n.all("sheet").count(),"symbols":n.all("symbol").map(|x|json!({"id":x.field("uuid"),"lib":x.field("lib_id"),"ref":x.all("property").find(|p|p.arg(1)=="Reference").map(|p|p.arg(2))})).collect::<Vec<_>>()}),
    )
}
pub fn translate(s: &str, id: &str, xy: [i64; 2]) -> Result<String> {
    edit_pcb(s, &[(id, xy, 0)], &[], &[], || unreachable!())
}

mod carry;
mod copper;
mod flip;
pub use carry::carry;
pub use copper::{CopperEdit, TrackEdit, ViaEdit, edit_copper};
pub use flip::flip;
mod edit;
mod facts;
mod ipc;
mod layout;
mod loads;
mod silk;
mod sim;
pub use facts::{Facts, datasheet_review, needs_datasheet};
pub use ipc::{ipc_review, named_voltage};
pub use silk::tidy_references;
pub use sim::{Circuit, Conditions, circuit};
mod straight;
pub use straight::{Gaps, step_review, straighten, track_ids};
mod sync;
pub use sync::synchronize;
pub mod packages;
mod placement;
pub use placement::{BoardSize, Placement, noise_review, placement_advice, resize, size_review};
mod polarity;
pub use edit::{Route, Via, edit_pcb};
pub use layout::{
    Options as LayoutOptions, Populated, Sheet, has_parts, is_template, populate, populate_design,
    shape,
};
pub use loads::{Loads, load_review, track_widths, wide_tracks};
mod outline;
mod page;
pub use page::{centre_board, keep_on_sheet, start_centred};
mod review;
mod zone;
pub use review::electrical_review;
pub use zone::{Islands, PadConnection, Zone, ZoneEdit, default_zones, refill, zones};
pub mod catalog;
pub mod schematic;
pub mod value;
pub mod wiring;

#[derive(serde::Serialize)]
pub struct Signal {
    pub name: String,
    pub pins: Vec<Pin>,
}
#[derive(serde::Serialize)]
pub struct Pin {
    pub reference: String,
    pub number: String,
    pub function: String,
    pub electrical_type: String,
}
#[derive(serde::Serialize)]
pub struct Component {
    /// What the library says about the part. Left out of results, which it would fill.
    #[serde(skip)]
    pub description: String,
    pub properties: value::Properties,
    pub library: String,
    pub reference: String,
    pub value: String,
    pub footprint: String,
    pub sheet: String,
    pub ids: Vec<String>,
}
#[derive(serde::Serialize)]
pub struct Netlist {
    pub sheets: Vec<String>,
    pub components: Vec<Component>,
    pub signals: Vec<Signal>,
}
pub fn resolved(s: &str) -> Result<Netlist> {
    let n = root(s)?;
    ensure!(
        n.tag() == "export" && n.field("version") == "E",
        "unsupported netlist"
    );
    let sheets = n
        .all("design")
        .next()
        .context("missing design")?
        .all("sheet")
        .map(|s| s.field("name").to_owned())
        .collect();
    let components = n
        .all("components")
        .next()
        .context("missing components")?
        .all("comp")
        .map(|p| Component {
            description: p
                .all("libsource")
                .next()
                .map(|s| s.field("description").to_owned())
                .unwrap_or_default(),
            library: p
                .all("libsource")
                .next()
                .map(|s| format!("{}:{}", s.field("lib"), s.field("part")))
                .unwrap_or_default(),
            properties: p
                .all("property")
                .filter(|q| {
                    value::FIELDS.contains(&q.field("name")) && !q.field("value").is_empty()
                })
                .map(|q| {
                    (
                        q.field("name").into(),
                        q.all("value")
                            .next()
                            .and_then(|node| node.kids.get(1))
                            .and_then(|node| serde_json::from_str::<String>(node.s).ok())
                            .unwrap_or_else(|| q.field("value").into()),
                    )
                })
                .collect(),
            reference: p.field("ref").to_owned(),
            value: p.field("value").to_owned(),
            footprint: p.field("footprint").to_owned(),
            sheet: p
                .all("sheetpath")
                .next()
                .map(|q| q.field("names"))
                .unwrap_or("")
                .to_owned(),
            ids: p
                .all("tstamps")
                .flat_map(|t| t.kids.iter().skip(1))
                .map(|v| v.s.trim_matches('"').to_owned())
                .collect(),
        })
        .collect();
    let signals = n
        .all("nets")
        .next()
        .context("missing nets")?
        .all("net")
        .map(|net| Signal {
            name: net.field("name").to_owned(),
            pins: net
                .all("node")
                .map(|p| Pin {
                    reference: p.field("ref").to_owned(),
                    number: p.field("pin").to_owned(),
                    function: p.field("pinfunction").to_owned(),
                    electrical_type: p.field("pintype").to_owned(),
                })
                .collect(),
        })
        .collect();
    Ok(Netlist {
        sheets,
        components,
        signals,
    })
}
pub mod router;
pub mod specctra;
