//! Named-net copper zones. CircuitForge writes the outline and settings only.
//! KiCad computes the fill, and `refill` copies its result back by zone UUID.
use super::edit::{Patches, apply, point};
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn default_thickness() -> i64 {
    250_000
}
fn default_gap() -> i64 {
    500_000
}
fn default_bridge() -> i64 {
    500_000
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PadConnection {
    /// Spokes across a clearance ring: KiCad's default, easier to solder.
    #[default]
    Thermal,
    /// Pads merge into the fill.
    Solid,
    /// Pads are cut out of the fill and need their own copper.
    None,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Islands {
    /// KiCad removes fill regions that touch no pad or via of the zone net.
    #[default]
    Remove,
    /// Keep isolated regions. KiCad reports them as isolated copper.
    Keep,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    pub net: String,
    pub layer: String,
    /// Closed polygon, at least three vertices, no repeated closing vertex.
    #[serde(default)]
    pub outline: Vec<[i64; 2]>,
    /// Gap from the fill to other nets. KiCad applies the larger of this and
    /// the net class or custom rule clearance.
    pub clearance_nm: i64,
    #[serde(default = "default_thickness")]
    pub min_thickness_nm: i64,
    #[serde(default)]
    pub pad_connection: PadConnection,
    #[serde(default = "default_gap")]
    pub thermal_gap_nm: i64,
    #[serde(default = "default_bridge")]
    pub thermal_bridge_nm: i64,
    #[serde(default)]
    pub priority: u32,
    #[serde(default)]
    pub islands: Islands,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Change the given settings of a saved zone. Everything else keeps its text.
#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct ZoneEdit {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net: Option<String>,
    /// Only for a zone on one layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Vec<[i64; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearance_nm: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_thickness_nm: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad_connection: Option<PadConnection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal_gap_nm: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal_bridge_nm: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<u32>,
}

/// The settings of a saved zone, or why it can only be edited in KiCad.
pub(super) fn settings(board: &Node, z: &Node) -> Result<Zone> {
    ensure!(
        z.all("keepout").next().is_none() && z.all("attr").next().is_none(),
        "rule areas and teardrops can only be edited in KiCad"
    );
    let layers = layers(z);
    ensure!(
        !layers.is_empty()
            && layers
                .iter()
                .all(|l| l.ends_with(".Cu") && !l.contains('*')),
        "a pour without plain copper layers can only be edited in KiCad"
    );
    let mut shapes = z.all("polygon");
    let pts = shapes.next().and_then(|p| p.all("pts").next());
    let pts = pts.context("a pour without an outline")?;
    ensure!(
        shapes.next().is_none() && pts.kids[1..].iter().all(|k| k.tag() == "xy"),
        "pours with holes or curves can only be edited in KiCad"
    );
    let connect = z.all("connect_pads").next().context("pour settings")?;
    let fill = z.all("fill").next().context("pour settings")?;
    ensure!(
        fill.field("mode") != "hatch",
        "hatched pours can only be edited in KiCad"
    );
    let or = |v: &str, other: i64| if v.is_empty() { Ok(other) } else { nm(v) };
    Ok(Zone {
        net: net_name(board, z).to_owned(),
        layer: layers[0].to_owned(),
        outline: pts.all("xy").map(pos).collect::<Result<_>>()?,
        clearance_nm: or(connect.field("clearance"), 0)?,
        min_thickness_nm: or(z.field("min_thickness"), default_thickness())?,
        pad_connection: match connect.arg(1) {
            "yes" => PadConnection::Solid,
            "no" => PadConnection::None,
            "thru_hole_only" => anyhow::bail!(
                "a pour with reliefs for through holes only can only be edited in KiCad"
            ),
            _ => PadConnection::Thermal,
        },
        thermal_gap_nm: or(fill.field("thermal_gap"), default_gap())?,
        thermal_bridge_nm: or(fill.field("thermal_bridge_width"), default_bridge())?,
        priority: z.field("priority").parse().unwrap_or(0),
        // Only new zones are limited to removal. A saved one keeps its mode.
        islands: Islands::Remove,
        name: None,
    })
}

/// Text changes for one edit. KiCad fills the zone again afterwards.
pub(super) fn patches(board: &Node, z: &Node, edit: &ZoneEdit) -> Result<Patches> {
    let old = settings(board, z)?;
    let pad = edit.pad_connection.unwrap_or(old.pad_connection);
    let new = Zone {
        net: edit.net.clone().unwrap_or_else(|| old.net.clone()),
        layer: edit.layer.clone().unwrap_or_else(|| old.layer.clone()),
        outline: edit.outline.clone().unwrap_or_else(|| old.outline.clone()),
        clearance_nm: edit.clearance_nm.unwrap_or(old.clearance_nm),
        min_thickness_nm: edit.min_thickness_nm.unwrap_or(old.min_thickness_nm),
        pad_connection: pad,
        thermal_gap_nm: edit.thermal_gap_nm.unwrap_or(old.thermal_gap_nm),
        thermal_bridge_nm: edit.thermal_bridge_nm.unwrap_or(old.thermal_bridge_nm),
        priority: edit.priority.unwrap_or(old.priority),
        ..old.clone()
    };
    new.check()?;
    let mm = |v: i64| format!("{:.6}", v as f64 / 1e6);
    let mut out: Patches = vec![];
    // The place behind the last child, for a setting that KiCad left out.
    let after = |n: &Node| n.r.end - 1..n.r.end - 1;
    let node = |n: &Node, key: &str, text: String| match n.all(key).next() {
        Some(k) => (k.r.clone(), text),
        None => (after(n), format!(" {text}")),
    };
    if new.net != old.net {
        let code = board.net_token(&new.net, "zone")?;
        out.push(node(z, "net", format!("(net {code})")));
        if let Some(name) = z.all("net_name").next() {
            let text = serde_json::to_string(&new.net)?;
            out.push((name.r.clone(), format!("(net_name {text})")));
        }
    }
    if new.layer != old.layer {
        ensure!(
            layers(z).len() == 1,
            "a pour on several layers keeps them. Change its layers in KiCad"
        );
        ensure!(
            super::router::LAYERS.contains(&new.layer.as_str())
                && board
                    .all("layers")
                    .any(|l| l.kids.iter().any(|a| a.arg(1) == new.layer)),
            "unsupported zone layer"
        );
        let l = z.all("layer").chain(z.all("layers")).next();
        let l = l.context("zone layer")?;
        out.push((l.r.clone(), format!("(layer \"{}\")", new.layer)));
    }
    if new.outline != old.outline {
        let mut text = String::from("(pts");
        for p in &new.outline {
            text.push_str(&format!(" (xy {})", point(*p)?));
        }
        let pts = z.all("polygon").next().and_then(|p| p.all("pts").next());
        out.push((pts.context("outline")?.r.clone(), text + ")"));
    }
    if (new.clearance_nm, pad) != (old.clearance_nm, old.pad_connection) {
        let word = match pad {
            PadConnection::Thermal => "",
            PadConnection::Solid => " yes",
            PadConnection::None => " no",
        };
        let text = format!("(connect_pads{word} (clearance {}))", mm(new.clearance_nm));
        out.push(node(z, "connect_pads", text));
    }
    if new.min_thickness_nm != old.min_thickness_nm {
        let text = format!("(min_thickness {})", mm(new.min_thickness_nm));
        out.push(node(z, "min_thickness", text));
    }
    if new.priority != old.priority {
        out.push(node(z, "priority", format!("(priority {})", new.priority)));
    }
    let fill = z.all("fill").next().context("pour settings")?;
    for (key, was, now) in [
        ("thermal_gap", old.thermal_gap_nm, new.thermal_gap_nm),
        (
            "thermal_bridge_width",
            old.thermal_bridge_nm,
            new.thermal_bridge_nm,
        ),
    ] {
        if was != now {
            out.push(node(fill, key, format!("({key} {})", mm(now))));
        }
    }
    ensure!(!out.is_empty(), "empty zone edit");
    // The old fill no longer fits.
    for k in z.kids.iter().filter(|k| k.tag() == "filled_polygon") {
        out.push((k.r.clone(), String::new()));
    }
    Ok(out)
}

fn cross(o: [i64; 2], a: [i64; 2], b: [i64; 2]) -> i128 {
    i128::from(a[0] - o[0]) * i128::from(b[1] - o[1])
        - i128::from(a[1] - o[1]) * i128::from(b[0] - o[0])
}
fn on_segment(p: [i64; 2], a: [i64; 2], b: [i64; 2]) -> bool {
    cross(a, b, p) == 0
        && (a[0].min(b[0])..=a[0].max(b[0])).contains(&p[0])
        && (a[1].min(b[1])..=a[1].max(b[1])).contains(&p[1])
}
/// Closed segments touch or cross.
fn touches(a: [i64; 2], b: [i64; 2], c: [i64; 2], d: [i64; 2]) -> bool {
    let [d1, d2, d3, d4] = [
        cross(c, d, a),
        cross(c, d, b),
        cross(a, b, c),
        cross(a, b, d),
    ];
    (d1.signum() * d2.signum() < 0 && d3.signum() * d4.signum() < 0)
        || on_segment(a, c, d)
        || on_segment(b, c, d)
        || on_segment(c, a, b)
        || on_segment(d, a, b)
}
fn edges(p: &[[i64; 2]]) -> impl Iterator<Item = ([i64; 2], [i64; 2])> + '_ {
    p.iter()
        .zip(p.iter().cycle().skip(1))
        .map(|(a, b)| (*a, *b))
}
fn inside(p: [i64; 2], poly: &[[i64; 2]]) -> bool {
    let mut odd = false;
    for (a, b) in edges(poly) {
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x =
                a[0] as f64 + (p[1] - a[1]) as f64 * (b[0] - a[0]) as f64 / (b[1] - a[1]) as f64;
            if (p[0] as f64) < x {
                odd = !odd;
            }
        }
    }
    odd
}
/// Twice the signed area in nm².
fn area2(p: &[[i64; 2]]) -> i128 {
    edges(p)
        .map(|(a, b)| i128::from(a[0]) * i128::from(b[1]) - i128::from(b[0]) * i128::from(a[1]))
        .sum()
}
fn overlap(a: &[[i64; 2]], b: &[[i64; 2]]) -> bool {
    edges(a).any(|(p, q)| edges(b).any(|(r, s)| touches(p, q, r, s)))
        || inside(a[0], b)
        || inside(b[0], a)
}

impl Zone {
    pub(super) fn check(&self) -> Result<()> {
        ensure!(
            self.islands == Islands::Remove,
            "island removal is required"
        );
        let n = self.outline.len();
        ensure!((3..=256).contains(&n), "zone outline needs 3 to 256 points");
        point(self.outline[0])?;
        for (i, (a, b)) in edges(&self.outline).enumerate() {
            point(a)?;
            ensure!(a != b, "zone outline repeats a vertex");
            // Non-adjacent edges must not meet: the outline is a simple polygon.
            for (j, (c, d)) in edges(&self.outline).enumerate().skip(i + 2) {
                if i == 0 && j == n - 1 {
                    continue;
                }
                ensure!(!touches(a, b, c, d), "zone outline crosses itself");
            }
        }
        // 0.01 mm² keeps KiCad from silently dropping a degenerate sliver.
        ensure!(
            area2(&self.outline).abs() >= 2 * 10_000_000_000,
            "zone outline area too small"
        );
        let mm = 0..=10_000_000;
        ensure!(mm.contains(&self.clearance_nm), "invalid zone clearance");
        ensure!(
            (10_000..=10_000_000).contains(&self.min_thickness_nm),
            "invalid zone minimum width"
        );
        ensure!(
            mm.contains(&self.thermal_gap_nm)
                && (10_000..=10_000_000).contains(&self.thermal_bridge_nm),
            "invalid thermal relief"
        );
        ensure!(self.priority <= 100, "zone priority above 100");
        if let Some(name) = &self.name {
            ensure!(
                (1..=64).contains(&name.chars().count())
                    && !name
                        .chars()
                        .any(|c| c.is_control() || c == '"' || c == '\\'),
                "invalid zone name"
            );
        }
        Ok(())
    }
    pub(super) fn write(&self, code: &str, uuid: &str) -> Result<String> {
        let legacy = if code.starts_with('"') {
            String::new()
        } else {
            format!(" (net_name {})", serde_json::to_string(&self.net)?)
        };
        let connect = match self.pad_connection {
            PadConnection::Thermal => "",
            PadConnection::Solid => " yes",
            PadConnection::None => " no",
        };
        let name = self
            .name
            .as_ref()
            .map_or(String::new(), |n| format!(" (name \"{n}\")"));
        let mut pts = String::new();
        for p in &self.outline {
            pts.push_str(&format!(" (xy {})", point(*p)?));
        }
        Ok(format!(
            "\n (zone (net {code}){legacy} (layer \"{}\") (uuid \"{uuid}\"){name} (hatch edge 0.5) (priority {}) (connect_pads{connect} (clearance {:.6})) (min_thickness {:.6}) (filled_areas_thickness no) (fill yes (thermal_gap {:.6}) (thermal_bridge_width {:.6}) (island_removal_mode {})) (polygon (pts{pts})))",
            self.layer,
            self.priority,
            self.clearance_nm as f64 / 1e6,
            self.min_thickness_nm as f64 / 1e6,
            self.thermal_gap_nm as f64 / 1e6,
            self.thermal_bridge_nm as f64 / 1e6,
            u8::from(self.islands == Islands::Keep),
        ))
    }
}

/// Reject equal-priority zones of different nets that overlap on one layer:
/// KiCad's fill order between them is not a design decision.
pub(super) fn conflicts(zones: &[Zone]) -> Result<()> {
    for (i, a) in zones.iter().enumerate() {
        for b in &zones[i + 1..] {
            ensure!(
                a.layer != b.layer
                    || a.net == b.net
                    || a.priority != b.priority
                    || !overlap(&a.outline, &b.outline),
                "zones {} and {} overlap on {} with equal priority; give one a higher priority",
                a.net,
                b.net,
                a.layer
            );
        }
    }
    Ok(())
}

pub(super) fn polygon(n: &Node) -> Vec<[f64; 2]> {
    n.all("pts")
        .next()
        .map(|p| {
            p.all("xy")
                .map(|x| {
                    [
                        x.arg(1).parse().unwrap_or(0.),
                        x.arg(2).parse().unwrap_or(0.),
                    ]
                })
                .collect()
        })
        .unwrap_or_default()
}
fn area_mm2(p: &[[f64; 2]]) -> f64 {
    p.iter()
        .zip(p.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        .abs()
        / 2.
}
/// KiCad 9 writes `(net 1) (net_name "GND")`; KiCad 10 writes `(net "GND")`.
pub(super) fn net_name<'a>(board: &Node<'a>, z: &Node<'a>) -> &'a str {
    let name = z.field("net_name");
    if !name.is_empty() {
        return name;
    }
    let net = z.all("net").next();
    match net {
        Some(n) if n.kids.get(1).is_some_and(|k| k.s.starts_with('"')) => n.arg(1),
        Some(n) => board
            .all("net")
            .find(|d| d.arg(1) == n.arg(1))
            .map_or(n.arg(1), |d| d.arg(2)),
        None => "",
    }
}
fn layers<'a>(z: &Node<'a>) -> Vec<&'a str> {
    z.all("layer")
        .chain(z.all("layers"))
        .flat_map(|l| (1..l.kids.len()).map(move |i| l.arg(i)))
        .collect()
}

pub(super) fn inside_f(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let mut odd = false;
    for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
        {
            odd = !odd;
        }
    }
    odd
}
fn crosses(a: [f64; 2], b: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let side = |o: [f64; 2], p: [f64; 2], q: [f64; 2]| {
        ((p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0])).signum()
    };
    poly.iter()
        .zip(poly.iter().cycle().skip(1))
        .any(|(&c, &d)| side(a, b, c) * side(a, b, d) < 0. && side(c, d, a) * side(c, d, b) < 0.)
}
// Thermal spokes stop at the plated annulus, leaving the hole centre empty.
// Test edges against the pad's inscribed disk, independent of its rotation.
pub(super) fn touches_disk(center: [f64; 2], radius: f64, pts: &[[f64; 2]]) -> bool {
    radius > 0.
        && pts.iter().zip(pts.iter().cycle().skip(1)).any(|(a, b)| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let (x, y) = (center[0] - a[0], center[1] - a[1]);
            let len = dx * dx + dy * dy;
            let t = if len > 0. {
                ((x * dx + y * dy) / len).clamp(0., 1.)
            } else {
                0.
            };
            (x - t * dx).powi(2) + (y - t * dy).powi(2) <= radius * radius
        })
}
type Anchor = (String, Option<String>, [f64; 2], Option<[f64; 2]>, f64);
/// Copper a fill region must reach to be connected: pads and vias, and
/// track segments (end, other end), with their net and layer (None = all).
fn anchors(s: &str) -> Result<Vec<Anchor>> {
    let data = super::pads(s)?;
    let mut out = vec![];
    let xy = |v: &Value| Some([v[0].as_f64()?, v[1].as_f64()?]);
    for f in data["footprints"].as_array().into_iter().flatten() {
        for p in f["pads"].as_array().into_iter().flatten() {
            if let (Some(net), Some(at)) = (p["net"].as_str(), xy(&p["xy_nm"])) {
                let layer =
                    (p["through"] != true).then(|| f["layer"].as_str().unwrap_or("").into());
                let radius = xy(&p["size"]).map_or(0., |sz| sz[0].min(sz[1]) / 2.);
                out.push((net.into(), layer, at.map(|v| v / 1e6), None, radius));
            }
        }
    }
    for t in data["tracks"].as_array().into_iter().flatten() {
        if let (Some(net), Some(a), Some(b)) = (t["net"].as_str(), xy(&t["start"]), xy(&t["end"])) {
            out.push((
                net.into(),
                t["layer"].as_str().map(Into::into),
                a,
                Some(b),
                0.,
            ));
        }
    }
    for v in data["vias"].as_array().into_iter().flatten() {
        if let (Some(net), Some(at)) = (v["net"].as_str(), xy(&v["at"])) {
            out.push((
                net.into(),
                None,
                at,
                None,
                v["size_mm"].as_f64().unwrap_or(0.) / 2.,
            ));
        }
    }
    Ok(out)
}

/// Zone settings and the stored KiCad fill, per zone. Areas use KiCad's
/// fractured polygons, so holes are already subtracted.
pub fn zones(s: &str) -> Result<Vec<Value>> {
    let n = root(s)?;
    let anchors = anchors(s)?;
    let mut out = vec![];
    for z in n.all("zone") {
        let net = net_name(&n, z);
        let connect = z.all("connect_pads").next();
        let fill = z.all("fill").next();
        let mut polygons = vec![];
        for f in z.all("filled_polygon") {
            let pts = polygon(f);
            let layer = f.field("layer");
            // KiCad marks islands only beside a connected region, so a
            // zone touching nothing at all needs this separate check.
            let connected = anchors.iter().any(|(n, l, p, q, radius)| {
                n == net
                    && l.as_deref().is_none_or(|l| l == layer)
                    && (inside_f(*p, &pts)
                        || touches_disk(*p, *radius, &pts)
                        || q.is_some_and(|q| inside_f(q, &pts) || crosses(*p, q, &pts)))
            });
            polygons.push(json!({
                "layer": layer,
                "xy_mm":pts.first(),
                "connected": connected,
                // KiCad 10 writes (island yes) on a kept region touching no item of the zone net.
                "island": f.all("island").any(|k| k.arg(1) != "no"),
                "points": pts.len(),
                "area_mm2": (area_mm2(&pts) * 1e4).round() / 1e4,
            }));
        }
        let area: f64 = polygons.iter().filter_map(|p| p["area_mm2"].as_f64()).sum();
        let islands = polygons.iter().filter(|p| p["island"] == true).count();
        let unconnected = polygons
            .iter()
            .filter(|p| p["island"] != true && p["connected"] != true)
            .count();
        let mode = fill.map_or("", |f| f.field("island_removal_mode"));
        out.push(json!({
            "id": z.field("uuid"),
            "name": (!z.field("name").is_empty()).then(|| z.field("name")),
            "net": net,
            "layers": layers(z),
            "priority": z.field("priority").parse::<u32>().unwrap_or(0),
            "clearance_mm": connect.map(|c| c.field("clearance").parse::<f64>().unwrap_or(0.)),
            "pad_connection": match connect.map(|c| c.arg(1)) {
                Some("yes") => "solid",
                Some("no") => "none",
                Some("thru_hole_only") => "thru_hole_only",
                _ => "thermal",
            },
            "min_thickness_mm": z.field("min_thickness").parse::<f64>().ok(),
            "thermal_gap_mm": fill.and_then(|f| f.field("thermal_gap").parse::<f64>().ok()),
            "thermal_bridge_mm": fill.and_then(|f| f.field("thermal_bridge_width").parse::<f64>().ok()),
            "islands": if mode == "1" { "keep" } else if mode == "2" { "below_area" } else { "remove" },
            "outline": z.all("polygon").map(polygon).collect::<Vec<_>>(),
            "fill": {
                "polygons": polygons.len(),
                "islands": islands,
                "unconnected": unconnected,
                "area_mm2": (area * 1e4).round() / 1e4,
                "regions": polygons,
            },
        }));
    }
    Ok(out)
}

/// Copy KiCad's computed fill into `s`. `filled` is the same board after
/// `kicad-cli pcb drc --refill-zones --save-board`, which may also reformat
/// or migrate the file, so only fill nodes are taken and matched by UUID.
pub fn refill(s: &str, filled: &str) -> Result<String> {
    let n = root(s)?;
    let f = root(filled)?;
    let mut fills: BTreeMap<&str, (&str, String, bool)> = BTreeMap::new();
    for z in f.all("zone") {
        let id = z.field("uuid");
        let text = z
            .kids
            .iter()
            .filter(|k| matches!(k.tag(), "filled_polygon" | "fill_segments"))
            .map(|k| format!("\n  {}", k.s))
            .collect::<String>();
        let on = z.all("fill").next().is_some_and(|x| x.arg(1) == "yes");
        ensure!(
            !id.is_empty() && fills.insert(id, (net_name(&f, z), text, on)).is_none(),
            "ambiguous refilled zone"
        );
    }
    let mut patches: Patches = vec![];
    let mut seen = std::collections::HashSet::new();
    for z in n.all("zone") {
        let id = z.field("uuid");
        ensure!(seen.insert(id), "ambiguous zone UUID");
        let (net, text, on) = fills.remove(id).context("zone missing after refill")?;
        ensure!(net == net_name(&n, z), "zone net changed during refill");
        for k in z
            .kids
            .iter()
            .filter(|k| matches!(k.tag(), "filled_polygon" | "fill_segments"))
        {
            // Drop the old node and the whitespace before it.
            let start = s[..k.r.start].trim_end().len();
            patches.push((start..k.r.end, String::new()));
        }
        if on && let Some(fill) = z.all("fill").next().filter(|x| x.arg(1) != "yes") {
            let tag = &fill.kids[0].r;
            patches.push((tag.end..tag.end, " yes".into()));
        }
        let end = z.r.end - 1;
        patches.push((end..end, text));
    }
    ensure!(fills.is_empty(), "refill added zones");
    apply(s, patches)
}

/// Default split pours use each net's pad envelope, including star resistor pads.
/// Clip the split at the gap between the two star pads on their dominant axis.
pub fn default_zones(text: &str, zones: &mut [Zone], inset: i64) -> Result<()> {
    if zones.iter().all(|z| !z.outline.is_empty()) {
        return Ok(());
    }
    let board = root(text)?;
    // KiCad clips the fill to outlines that are not rectangles.
    let edge = super::outline::loops(&board)?.swap_remove(0);
    let side = |i: usize| edge.iter().map(move |p| p[i]);
    let a = [0, 1].map(|i| side(i).min().unwrap());
    let b = [0, 1].map(|i| side(i).max().unwrap());
    let data = super::pads(text)?;
    let mut contacts = Vec::new();
    for f in data["footprints"].as_array().unwrap() {
        for p in f["pads"].as_array().unwrap() {
            if let Some(net) = p["net"].as_str() {
                let xy: [i64; 2] = serde_json::from_value(p["xy_nm"].clone())?;
                contacts.push((net, xy, f["ref"].as_str().unwrap_or("")))
            }
        }
    }
    let nets: Vec<_> = zones
        .iter()
        .map(|z| (z.layer.clone(), z.net.clone()))
        .collect();
    for z in zones.iter_mut().filter(|z| z.outline.is_empty()) {
        let gap = inset.max(500_000);
        ensure!(gap <= 100_000_000, "invalid edge clearance");
        let mut lo = a.map(|v| v + gap);
        let mut hi = b.map(|v| v - gap);
        let pads: Vec<_> = contacts.iter().filter(|p| p.0 == z.net).collect();
        ensure!(!pads.is_empty(), "no pad on {}", z.net);
        for (_, other) in nets
            .iter()
            .filter(|(layer, net)| layer == &z.layer && net != &z.net)
        {
            for i in 0..2 {
                lo[i] = lo[i].max(pads.iter().map(|p| p.1[i]).min().unwrap() - 3_000_000);
                hi[i] = hi[i].min(pads.iter().map(|p| p.1[i]).max().unwrap() + 3_000_000);
            }
            if let Some((p, q)) = pads.iter().find_map(|p| {
                if !p.2.starts_with("R") && !p.2.starts_with("NT") {
                    return None;
                }
                contacts
                    .iter()
                    .find(|q| q.0 == other && q.2 == p.2)
                    .map(|q| (p.1, q.1))
            }) {
                let i = usize::from((p[1] - q[1]).abs() > (p[0] - q[0]).abs());
                let mid = (p[i] + q[i]) / 2;
                if p[i] < q[i] {
                    hi[i] = hi[i].min(mid - 1)
                } else {
                    lo[i] = lo[i].max(mid + 1)
                }
            }
        }
        ensure!(
            (0..2).all(|i| lo[i] < hi[i])
                && pads
                    .iter()
                    .any(|p| (0..2).all(|i| lo[i] <= p.1[i] && p.1[i] <= hi[i])),
            "no pad inside default pour for {}",
            z.net
        );
        z.outline = vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thermal_spoke_reaches_annulus_without_covering_drill() -> Result<()> {
        let board = r#"(kicad_pcb (footprint "PTH"(layer "F.Cu")(at 5 5)
    (pad "1" thru_hole circle(at 0 0)(size 3 3)(drill 1.5)(net "GND")))
    (zone(net "GND")(layer "B.Cu")(filled_polygon(layer "B.Cu")
      (pts(xy 6.2 4.8)(xy 10 4.8)(xy 10 5.2)(xy 6.2 5.2)))))"#;
        assert_eq!(zones(board)?[0]["fill"]["unconnected"], 0);
        assert_eq!(
            zones(&board.replace("6.2 ", "6.6 "))?[0]["fill"]["unconnected"],
            1
        );
        assert_eq!(
            zones(&board.replace("thru_hole", "smd"))?[0]["fill"]["unconnected"],
            1
        );
        Ok(())
    }

    const SAVED: &str = r#"(kicad_pcb (version 20260206)(layers (0 "F.Cu" signal)(2 "B.Cu" signal))
    (footprint "A"(layer "F.Cu")(at 5 5)(pad "1" smd rect(at 0 0)(size 1 1)(net "GND"))
    (pad "2" smd rect(at 3 0)(size 1 1)(net "+5V")))
    (zone (net "GND")(layer "B.Cu")(uuid "z1")(hatch edge 0.5)(connect_pads (clearance 0.3))
      (min_thickness 0.25)(filled_areas_thickness no)(fill yes (thermal_gap 0.5)(thermal_bridge_width 0.5)(smoothing fillet)(radius 1))
      (polygon (pts (xy 0 0)(xy 20 0)(xy 20 20)(xy 0 20)))
      (filled_polygon (layer "B.Cu")(pts (xy 0 0)(xy 20 0)(xy 20 20)))))"#;
    fn change(board: &str, edit: Value) -> Result<String> {
        let edit = serde_json::from_value(json!({"zones":[edit]}))?;
        super::super::edit_copper(board, &edit, || Ok("new".into()))
    }
    #[test]
    fn a_saved_pour_changes_only_where_asked() -> Result<()> {
        let out = change(
            SAVED,
            json!({"id":"z1","net":"+5V","layer":"F.Cu","priority":2,"clearance_nm":400000,
                "pad_connection":"solid","thermal_gap_nm":600000,
                "outline":[[0,0],[10000000,0],[10000000,10000000]]}),
        )?;
        for part in [
            r#"(net "+5V")(layer "F.Cu")(uuid "z1")(hatch edge 0.5)(connect_pads yes (clearance 0.400000))"#,
            "(fill yes (thermal_gap 0.600000)(thermal_bridge_width 0.5)(smoothing fillet)(radius 1))",
            "(pts (xy 0.000000 0.000000) (xy 10.000000 0.000000) (xy 10.000000 10.000000))",
            "(priority 2)",
        ] {
            assert!(out.contains(part), "{part} in {out}");
        }
        assert!(!out.contains("filled_polygon"));
        let now = &zones(&out)?[0];
        assert_eq!((&now["net"], &now["priority"]), (&json!("+5V"), &json!(2)));
        // An older board also names the net beside its number.
        let old = SAVED
            .replace("20260206", "20241229")
            .replace(
                r#"(footprint "A""#,
                r#"(net 1 "GND")(net 2 "+5V")(footprint "A""#,
            )
            .replace(r#"(zone (net "GND")"#, r#"(zone (net 1)(net_name "GND")"#);
        let out = change(&old, json!({"id":"z1","net":"+5V"}))?;
        assert!(out.contains(r#"(zone (net 2)(net_name "+5V")(layer "B.Cu")"#));
        Ok(())
    }
    #[test]
    fn pours_that_need_kicad_are_left_alone() {
        let edit = || json!({"id":"z1","priority":1});
        let why = |board: &str| change(board, edit()).err().unwrap().to_string();
        let hole = SAVED.replace(
            "(xy 0 20))",
            "(xy 0 20)(arc (start 0 20)(mid 1 9)(end 0 0)))",
        );
        assert!(why(&hole).contains("curves"));
        assert!(why(&SAVED.replace("(hatch", "(locked yes)(hatch")).contains("locked"));
        assert!(why(&SAVED.replace("(hatch", "(attr (teardrop))(hatch")).contains("teardrops"));
        let two = SAVED.replace(r#"(layer "B.Cu")(uuid"#, r#"(layers "F.Cu" "B.Cu")(uuid"#);
        assert!(change(&two, edit()).is_ok());
        assert!(change(&two, json!({"id":"z1","layer":"F.Cu"})).is_err());
        assert!(
            change(SAVED, json!({"id":"z1"})).is_err(),
            "nothing to change"
        );
        let crossing = json!([[0, 0], [5000000, 5000000], [5000000, 0], [0, 5000000]]);
        assert!(change(SAVED, json!({"id":"z1","outline":crossing})).is_err());
        let gone = serde_json::from_value(json!({"remove":["z1"]})).unwrap();
        let out = super::super::edit_copper(SAVED, &gone, || Ok("new".into())).unwrap();
        assert!(!out.contains("(zone"));
    }
}
