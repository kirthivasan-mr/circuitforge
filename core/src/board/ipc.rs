//! Selected design rules from IPC-2221 on the finished copper: spacing by
//! voltage, rings around holes, hole depth, solderable plane connections and
//! layer changes that are not needed. Not a certificate of conformity.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

type Mm = [f64; 2];
/// Upper voltage of a row, and the spacing in mm for inner copper (B1), outer
/// copper under solder mask (B4) and bare pads (A6). From IPC-2221 table 6-1.
const SPACING: [(f64, [f64; 3]); 9] = [
    (15., [0.05, 0.05, 0.13]),
    (30., [0.05, 0.05, 0.25]),
    (50., [0.1, 0.13, 0.4]),
    (100., [0.1, 0.13, 0.5]),
    (150., [0.2, 0.4, 0.8]),
    (170., [0.2, 0.4, 0.8]),
    (250., [0.2, 0.4, 0.8]),
    (300., [0.2, 0.4, 0.8]),
    (500., [0.25, 0.8, 1.5]),
];
/// Pad radius beyond the hole: a 0.05 mm ring for class 2 plus the usual 0.1 mm
/// for drilling and alignment (producibility level C).
const RING: f64 = 0.15;
/// Board thickness by hole diameter that plates reliably.
const ASPECT: f64 = 8.;

pub(super) fn spacing(volts: f64, kind: usize) -> f64 {
    SPACING.iter().find(|(v, _)| volts <= *v).map_or_else(
        || SPACING[8].1[kind] + (volts - 500.) * [0.0025, 0.00305, 0.00305][kind],
        |r| r.1[kind],
    )
}
/// Voltage in a net name, such as +3V3, 12V or -5V.
pub fn named_voltage(net: &str) -> Option<f64> {
    if review::ground(net) {
        return Some(0.);
    }
    let name = net.rsplit('/').next()?.to_ascii_uppercase();
    let (sign, rest) = match name.strip_prefix('-') {
        Some(r) => (-1., r),
        None => (1., name.strip_prefix('+').unwrap_or(&name)),
    };
    let (whole, tail) = rest.split_once('V')?;
    let tail: String = tail.chars().take_while(char::is_ascii_digit).collect();
    let v: f64 = if tail.is_empty() {
        whole.parse().ok()?
    } else {
        whole.parse::<u32>().ok()?;
        format!("{whole}.{tail}").parse().ok()?
    };
    Some(sign * v)
}
fn voltage(net: &str, loads: &Loads) -> Option<f64> {
    loads
        .voltages_v
        .get(net)
        .copied()
        .or_else(|| named_voltage(net))
}

/// Copper as a line or closed outline with a radius.
pub(super) struct Shape<'a> {
    pub net: &'a str,
    /// None for copper on every layer.
    pub layer: Option<&'a str>,
    pub points: Vec<Mm>,
    pub closed: bool,
    pub r: f64,
    pub pad: bool,
    id: &'a str,
    pub lo: Mm,
    pub hi: Mm,
}
impl<'a> Shape<'a> {
    pub fn new(
        net: &'a str,
        layer: Option<&'a str>,
        points: Vec<Mm>,
        closed: bool,
        r: f64,
    ) -> Self {
        let edge =
            |i: usize, f: fn(f64, f64) -> f64, from: f64| points.iter().map(|p| p[i]).fold(from, f);
        Self {
            net,
            layer,
            lo: [0, 1].map(|i| edge(i, f64::min, f64::MAX) - r),
            hi: [0, 1].map(|i| edge(i, f64::max, f64::MIN) + r),
            points,
            closed,
            r,
            pad: false,
            id: "",
        }
    }
    pub fn edges(&self) -> impl Iterator<Item = (Mm, Mm)> + '_ {
        let n = self.points.len();
        let count = if n == 1 {
            1
        } else if self.closed {
            n
        } else {
            n - 1
        };
        (0..count).map(move |i| (self.points[i], self.points[(i + 1) % n]))
    }
    pub fn apart(&self, o: &Shape) -> f64 {
        let mut best = f64::MAX;
        for (a, b) in self.edges() {
            for (c, d) in o.edges() {
                best = best.min(between(a, b, c, d));
            }
        }
        if self.closed && zone::inside_f(o.points[0], &self.points)
            || o.closed && zone::inside_f(self.points[0], &o.points)
        {
            return 0.;
        }
        (best - self.r - o.r).max(0.)
    }
    pub fn close(&self, o: &Shape, by: f64) -> bool {
        (0..2).all(|i| self.lo[i] - by < o.hi[i] && o.lo[i] - by < self.hi[i])
    }
    fn on(&self, layer: &str) -> bool {
        self.layer.is_none_or(|l| l == layer)
    }
}
pub(super) fn to_line(p: Mm, a: Mm, b: Mm) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0] * d[0] + d[1] * d[1];
    let t = if l == 0. {
        0.
    } else {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0., 1.)
    };
    (p[0] - a[0] - t * d[0]).hypot(p[1] - a[1] - t * d[1])
}
pub(super) fn between(a: Mm, b: Mm, c: Mm, d: Mm) -> f64 {
    let side = |p: Mm, q: Mm, r: Mm| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    if side(a, b, c) * side(a, b, d) < 0. && side(c, d, a) * side(c, d, b) < 0. {
        return 0.;
    }
    to_line(a, c, d)
        .min(to_line(b, c, d))
        .min(to_line(c, a, b))
        .min(to_line(d, a, b))
}
fn at(n: &Node, key: &str) -> Result<Mm> {
    Ok(pos(n.all(key).next().context("missing position")?)?.map(|v| v as f64 / 1e6))
}
fn number(n: &Node, key: &str) -> f64 {
    n.field(key).parse().unwrap_or(0.)
}
fn nm(p: Mm) -> [i64; 2] {
    p.map(|v| (v * 1e6).round() as i64)
}
/// Tracks, vias and pads of the board.
pub(super) fn copper<'a>(b: &Node<'a>) -> Result<Vec<Shape<'a>>> {
    let mut out = vec![];
    for t in b.all("segment").chain(b.all("arc")) {
        let mut points = vec![at(t, "start")?, at(t, "end")?];
        if t.tag() == "arc" {
            points.insert(1, at(t, "mid")?);
        }
        let mut s = Shape::new(
            zone::net_name(b, t),
            Some(t.field("layer")),
            points,
            false,
            number(t, "width") / 2.,
        );
        s.id = t.field("uuid");
        out.push(s);
    }
    for v in b.all("via") {
        let mut s = Shape::new(
            zone::net_name(b, v),
            None,
            vec![at(v, "at")?],
            false,
            number(v, "size") / 2.,
        );
        s.id = v.field("uuid");
        out.push(s);
    }
    for f in b.all("footprint") {
        let pose = f.all("at").next().context("missing footprint pose")?;
        let (origin, angle) = (pos(pose)?, degrees(pose)?);
        for p in f.all("pad") {
            let (Some(place), Some(size)) = (p.all("at").next(), p.all("size").next()) else {
                continue;
            };
            if p.arg(2) == "np_thru_hole" {
                continue;
            }
            let (c, turn) = (turned(pos(place)?, angle), degrees(place)?);
            let half = pos(size)?.map(|v| v / 2);
            let layer = if p.arg(2) == "smd" {
                Some(f.field("layer"))
            } else {
                None
            };
            let round = p.arg(3) == "circle";
            let points = if round {
                vec![[0, 0]]
            } else {
                vec![
                    [-half[0], -half[1]],
                    [half[0], -half[1]],
                    half,
                    [-half[0], half[1]],
                ]
            }
            .into_iter()
            .map(|q| {
                let q = turned(q, turn);
                [0, 1].map(|i| (origin[i] + c[i] + q[i]) as f64 / 1e6)
            })
            .collect();
            let mut s = Shape::new(
                zone::net_name(b, p),
                layer,
                points,
                !round,
                if round { half[0] as f64 / 1e6 } else { 0. },
            );
            s.pad = true;
            out.push(s);
        }
    }
    Ok(out)
}

fn holes(b: &Node, out: &mut Vec<Value>) -> Result<()> {
    let thick = b
        .all("general")
        .next()
        .map_or(0., |g| number(g, "thickness"));
    let thick = if thick > 0. { thick } else { 1.6 };
    let mut small: BTreeMap<String, (Mm, Vec<&str>, i64)> = BTreeMap::new();
    let mut deep: BTreeMap<String, (Mm, usize)> = BTreeMap::new();
    for v in b.all("via") {
        let (size, drill) = (number(v, "size"), number(v, "drill"));
        if drill <= 0. {
            continue;
        }
        if (size - drill) / 2. + 1e-6 < RING {
            let want = ((drill + 2. * RING) * 1e6).round() as i64;
            small
                .entry(format!("{size}/{drill}"))
                .or_insert((at(v, "at")?, vec![], want))
                .1
                .push(v.field("uuid"));
        }
        if thick / drill > ASPECT + 1e-6 {
            deep.entry(drill.to_string()).or_insert((at(v, "at")?, 0)).1 += 1;
        }
    }
    for (size, (at, ids, want)) in small {
        let vias: Vec<_> = ids
            .iter()
            .take(50)
            .map(|id| json!({"id":id,"size_nm":want}))
            .collect();
        out.push(json!({"kind":"annular_ring","xy_nm":nm(at),"vias":ids.len(),"fix":{"copper":{"vias":vias}},
            "message":format!("{} via(s) of {size} mm leave less than {RING} mm of copper around the hole. IPC-2221 class 2 needs a larger pad or a smaller drill.", ids.len())}));
    }
    for (drill, (at, count)) in deep {
        out.push(json!({"kind":"via_aspect","xy_nm":nm(at),"vias":count,
            "message":format!("{count} via(s) with a {drill} mm hole in a {thick} mm board are deeper than {ASPECT} times their width and are hard to plate. Use a larger drill.")}));
    }
    // Through pads joined without spokes draw the heat away while soldering.
    for z in b
        .all("zone")
        .filter(|z| z.all("connect_pads").any(|c| c.arg(1) == "yes"))
    {
        let net = zone::net_name(b, z);
        let fills: Vec<_> = z.all("filled_polygon").map(zone::polygon).collect();
        for f in b.all("footprint") {
            let pose = f.all("at").next().context("missing footprint pose")?;
            let (origin, angle) = (pos(pose)?, degrees(pose)?);
            for p in f
                .all("pad")
                .filter(|p| p.arg(2) == "thru_hole" && zone::net_name(b, p) == net)
            {
                let c = turned(pos(p.all("at").next().context("pad position")?)?, angle);
                let c = [0, 1].map(|i| (origin[i] + c[i]) as f64 / 1e6);
                if fills.iter().any(|f| zone::inside_f(c, f)) {
                    let r = f
                        .all("property")
                        .find(|p| p.arg(1) == "Reference")
                        .map_or("", |p| p.arg(2));
                    out.push(json!({"kind":"solid_through_pad","reference":r,"pin":p.arg(1),"net":net,"xy_nm":nm(c),
                        "message":format!("{r}.{} is a through pad joined to the {net} pour without spokes. Use pad_connection thermal so that it can be soldered.", p.arg(1))}));
                }
            }
        }
    }
    Ok(())
}

/// Spacing between copper of nets whose voltages are known and differ by more
/// than 15 V. Smaller differences are covered by the clearance rules.
fn high_voltage(b: &Node, all: &[Shape], loads: &Loads, out: &mut Vec<Value>) {
    let high: BTreeMap<&str, f64> = all
        .iter()
        .filter_map(|s| Some((s.net, voltage(s.net, loads)?)))
        .filter(|(n, v)| !n.is_empty() && v.abs() > 15.)
        .collect();
    if high.is_empty() {
        return;
    }
    let mut fills = vec![];
    for z in b.all("zone") {
        for f in z.all("filled_polygon") {
            let points = zone::polygon(f);
            if points.len() > 2 {
                fills.push(Shape::new(
                    zone::net_name(b, z),
                    Some(f.field("layer")),
                    points,
                    true,
                    0.,
                ));
            }
        }
    }
    let mut worst: BTreeMap<(&str, &str), (f64, f64, f64, Mm)> = BTreeMap::new();
    for a in all
        .iter()
        .chain(&fills)
        .filter(|s| high.contains_key(s.net))
    {
        for o in all.iter().chain(&fills) {
            if o.net == a.net || a.layer.is_some() && o.layer.is_some() && a.layer != o.layer {
                continue;
            }
            // Two high nets are compared once.
            if high.contains_key(o.net) && o.net < a.net {
                continue;
            }
            let volts = (high[a.net] - voltage(o.net, loads).unwrap_or(0.)).abs();
            let layer = a.layer.or(o.layer).unwrap_or("F.Cu");
            let kind = if a.pad || o.pad {
                2
            } else {
                usize::from(matches!(layer, "F.Cu" | "B.Cu"))
            };
            let need = spacing(volts, kind);
            if volts <= 15. || !a.close(o, need) {
                continue;
            }
            let gap = a.apart(o);
            if gap + 1e-4 < need {
                let entry = worst
                    .entry((a.net, o.net))
                    .or_insert((f64::MAX, 0., 0., a.points[0]));
                if gap - need < entry.0 - entry.1 {
                    *entry = (
                        gap,
                        need,
                        volts,
                        if a.points.len() < o.points.len() {
                            a.points[0]
                        } else {
                            o.points[0]
                        },
                    );
                }
            }
        }
    }
    for ((a, o), (gap, need, volts, at)) in worst.into_iter().take(20) {
        let other = if o.is_empty() {
            "copper without a net"
        } else {
            o
        };
        out.push(json!({"kind":"voltage_spacing","net":a,"other_net":o,"xy_nm":nm(at),"gap_mm":(gap*1000.).round()/1000.,"needed_mm":need,
            "message":format!("{a} and {other} differ by {volts} V but come as close as {gap:.3} mm. IPC-2221 asks for {need} mm here. Move the copper apart, or raise clearance_nm of the pour.")}));
    }
}

/// Layer changes a net does not need: two vias around a piece of track that also
/// fits on the layer it came from, and vias with copper on one layer only.
fn needless_vias(b: &Node, all: &[Shape], clearance: f64, out: &mut Vec<Value>) {
    let fixed = super::copper::fixed_ids(b);
    let poured: BTreeSet<&str> = b.all("zone").map(|z| zone::net_name(b, z)).collect();
    let same = |a: Mm, b: Mm| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4;
    let is_via = |s: &Shape| s.layer.is_none() && !s.pad;
    let mut pads: BTreeMap<&str, usize> = BTreeMap::new();
    let mut count: BTreeMap<&str, (usize, Mm)> = BTreeMap::new();
    for s in all {
        if s.pad {
            *pads.entry(s.net).or_default() += 1;
        } else if is_via(s) {
            count.entry(s.net).or_insert((0, s.points[0])).0 += 1;
        }
    }
    let mut done = BTreeSet::new();
    for via in all.iter().filter(|s| {
        is_via(s) && !s.net.is_empty() && !poured.contains(s.net) && !fixed.contains(s.id)
    }) {
        let near: Vec<&Shape> = all
            .iter()
            .filter(|s| {
                s.net == via.net && s.id != via.id && s.close(via, 0.) && s.apart(via) < 1e-6
            })
            .collect();
        if near.iter().any(|s| s.layer.is_none()) {
            continue;
        }
        let layers: BTreeSet<&str> = near.iter().filter_map(|s| s.layer).collect();
        if layers.len() == 1 && !done.contains(via.id) {
            done.insert(via.id);
            out.push(json!({"kind":"needless_via","net":via.net,"xy_nm":nm(via.points[0]),"fix":{"copper":{"remove":[via.id]}},
                "message":format!("A via of {} has copper on {} only. Remove it.", via.net, layers.first().unwrap())}));
            continue;
        }
        if layers.len() != 2 {
            continue;
        }
        for away in &layers {
            let Some(home) = layers.iter().find(|l| *l != away) else {
                continue;
            };
            // Follow the piece on the other layer to the via at its end.
            let (mut here, mut chain, mut last) = (via.points[0], vec![], via.id);
            let end = loop {
                let next: Vec<&Shape> = all
                    .iter()
                    .filter(|s| {
                        s.net == via.net
                            && s.id != last
                            && s.on(away)
                            && !chain.iter().any(|c: &&Shape| std::ptr::eq(*c, *s))
                    })
                    .filter(|s| {
                        s.points.iter().any(|p| same(*p, here))
                            || s.pad && s.apart(&Shape::new("", None, vec![here], false, 0.)) == 0.
                    })
                    .collect();
                match next.as_slice() {
                    [one] if is_via(one) => break Some(*one),
                    [one]
                        if !one.pad
                            && one.points.len() == 2
                            && !fixed.contains(one.id)
                            && chain.len() < 64 =>
                    {
                        here = if same(one.points[0], here) {
                            one.points[1]
                        } else {
                            one.points[0]
                        };
                        last = one.id;
                        chain.push(*one);
                    }
                    _ => break None,
                }
            };
            let Some(end) = end.filter(|e| {
                !fixed.contains(e.id) && !done.contains(e.id) && !done.contains(via.id)
            }) else {
                continue;
            };
            let returns = all.iter().any(|s| {
                s.net == via.net
                    && s.layer == Some(*home)
                    && s.close(end, 0.)
                    && s.apart(end) < 1e-6
            });
            let only = all.iter().all(|s| {
                s.net != via.net
                    || s.layer.is_none_or(|l| l == *home || l == *away)
                    || !s.close(end, 0.)
                    || s.apart(end) > 1e-6
            });
            let free = chain.iter().all(|c| {
                all.iter().all(|o| {
                    o.net == via.net
                        || !o.on(home)
                        || !c.close(o, clearance)
                        || c.apart(o) >= clearance
                })
            });
            if chain.is_empty() || !returns || !only || !free {
                continue;
            }
            done.extend([via.id, end.id]);
            let remove: Vec<&str> = [via.id, end.id]
                .into_iter()
                .chain(chain.iter().map(|c| c.id))
                .collect();
            let tracks: Vec<_> = chain
                .iter()
                .map(|c| json!({"net":via.net,"layer":home,"width_nm":(c.r * 2e6).round() as i64,"points":[nm(c.points[0]),nm(c.points[1])]}))
                .collect();
            out.push(json!({"kind":"needless_via","net":via.net,"xy_nm":nm(via.points[0]),"vias":2,"fix":{"copper":{"remove":remove,"tracks":tracks}},
                "message":format!("{} goes to {away} and back through two vias, but this piece also fits on {home}. Move it there and drop both vias.", via.net)}));
        }
    }
    for (net, (vias, at)) in count {
        let ends = pads.get(net).copied().unwrap_or(0);
        if vias > 2 * ends.max(2) - 2
            && !net.is_empty()
            && !poured.contains(net)
            && !review::ground(net)
            && !review::supply(net)
        {
            out.push(json!({"kind":"many_vias","net":net,"xy_nm":nm(at),"vias":vias,"pads":ends,
                "message":format!("{net} joins {ends} pads with {vias} vias. Reroute it with fewer layer changes, or turn or move a part so that it needs none.")}));
        }
    }
}

/// `clearance_mm` is the smallest gap the board's rules allow between nets.
pub fn ipc_review(text: &str, loads: &Loads, clearance_mm: f64) -> Result<Vec<Value>> {
    let b = root(text)?;
    let all = copper(&b)?;
    let mut out = vec![];
    holes(&b, &mut out)?;
    high_voltage(&b, &all, loads, &mut out);
    needless_vias(&b, &all, clearance_mm.max(0.1), &mut out);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn kinds(board: &str) -> Vec<Value> {
        let text = format!(r#"(kicad_pcb (version 20260206) (general (thickness 1.6)) {board})"#);
        ipc_review(&text, &Loads::default(), 0.2).unwrap()
    }
    fn seg(net: &str, layer: &str, a: [f64; 2], b: [f64; 2], id: &str) -> String {
        format!(
            r#"(segment (start {} {})(end {} {})(width 0.25)(layer "{layer}")(net "{net}")(uuid "{id}"))"#,
            a[0], a[1], b[0], b[1]
        )
    }
    fn via(net: &str, x: f64, id: &str) -> String {
        format!(
            r#"(via (at {x} 10)(size 0.6)(drill 0.3)(layers "F.Cu" "B.Cu")(net "{net}")(uuid "{id}"))"#
        )
    }
    #[test]
    fn voltages_from_names() {
        for (name, volts) in [
            ("+3V3", 3.3),
            ("/PSU/12V", 12.),
            ("-5V", -5.),
            ("GND", 0.),
            ("+1V8", 1.8),
            ("3.3V", 3.3),
        ] {
            assert_eq!(named_voltage(name), Some(volts), "{name}");
        }
        for name in ["VBUS", "SDA", "V_REF", "+VIN", "LEVEL"] {
            assert_eq!(named_voltage(name), None, "{name}");
        }
        assert_eq!(
            [spacing(12., 2), spacing(48., 1), spacing(230., 2)],
            [0.13, 0.13, 0.8]
        );
        assert!((spacing(600., 0) - 0.5).abs() < 1e-9);
    }
    #[test]
    fn spacing_follows_the_voltage() {
        let pair = |net: &str, gap: f64| {
            seg(net, "F.Cu", [0., 0.], [10., 0.], "a")
                + &seg("SDA", "F.Cu", [0., 0.25 + gap], [10., 0.25 + gap], "b")
        };
        assert!(kinds(&pair("+12V", 0.05)).is_empty());
        assert!(kinds(&pair("+48V", 0.2)).is_empty());
        let v = kinds(&pair("+230V", 0.2));
        assert_eq!(
            (&v[0]["kind"], &v[0]["needed_mm"]),
            (&json!("voltage_spacing"), &json!(0.4))
        );
        assert!(
            kinds(&pair("+230V", 0.2).replace(
                r#"(layer "F.Cu")(net "SDA")"#,
                r#"(layer "B.Cu")(net "SDA")"#
            ))
            .is_empty()
        );
    }
    #[test]
    fn finds_layer_changes_that_are_not_needed() {
        let trip = seg("SDA", "F.Cu", [0., 10.], [5., 10.], "a")
            + &via("SDA", 5., "v1")
            + &seg("SDA", "B.Cu", [5., 10.], [9., 10.], "b")
            + &via("SDA", 9., "v2")
            + &seg("SDA", "F.Cu", [9., 10.], [14., 10.], "c");
        let v = kinds(&trip);
        assert_eq!(v.len(), 1, "{v:?}");
        assert_eq!(v[0]["fix"]["copper"]["remove"], json!(["v1", "v2", "b"]));
        assert_eq!(v[0]["fix"]["copper"]["tracks"][0]["layer"], "F.Cu");
        // A track in the way is a reason for the trip.
        assert!(kinds(&(trip.clone() + &seg("SCL", "F.Cu", [7., 5.], [7., 15.], "d"))).is_empty());
        // Copper on one side only.
        let stub = seg("SDA", "F.Cu", [0., 10.], [5., 10.], "a") + &via("SDA", 5., "v1");
        assert_eq!(kinds(&stub)[0]["fix"]["copper"]["remove"], json!(["v1"]));
    }
    #[test]
    fn rings_and_deep_holes() {
        let v = kinds(
            &via("GND", 5., "v")
                .replace("0.3)", "0.15)")
                .replace("(size 0.6)", "(size 0.4)"),
        );
        let found: Vec<_> = v.iter().map(|k| k["kind"].as_str().unwrap()).collect();
        assert_eq!(found[..2], ["annular_ring", "via_aspect"]);
        assert_eq!(v[0]["fix"]["copper"]["vias"][0]["size_nm"], 450_000);
    }
}
