//! Advisory checks on placed copper. Locations are board nanometres.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

type Point = [i64; 2];
type Mm = [f64; 2];
struct Pin<'a> {
    reference: &'a str,
    number: &'a str,
    net: &'a str,
    at: Point,
    kind: &'a str,
    function: &'a str,
}
pub(super) fn ground(net: &str) -> bool {
    let name = net
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    name.contains("GND") || matches!(name.as_str(), "VSS" | "VSSA" | "VSSD" | "0V")
}
pub(super) fn supply(net: &str) -> bool {
    let name = net
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    ["VCC", "VDD", "AVDD", "DVDD", "VBAT", "VBUS", "VIN", "VREF"]
        .iter()
        .any(|k| name.starts_with(k))
        || name
            .trim_start_matches(['+', '-'])
            .starts_with(|c: char| c.is_ascii_digit())
            && name.contains('V')
}
fn pad_review(b: &Node, warnings: &mut Vec<Value>) -> Result<()> {
    let mut parts: BTreeMap<&str, Vec<Pin>> = BTreeMap::new();
    for f in b.all("footprint") {
        let Some(r) = f
            .all("property")
            .find(|p| p.arg(1) == "Reference")
            .map(|p| p.arg(2))
        else {
            continue;
        };
        let pose = f.all("at").next().context("missing footprint pose")?;
        let [x, y] = pos(pose)?;
        let (sin, cos) = (-pose.arg(3).parse::<f64>().unwrap_or(0.))
            .to_radians()
            .sin_cos();
        for pad in f.all("pad") {
            let net = zone::net_name(b, pad);
            if net.is_empty() || net.starts_with("unconnected-") {
                continue;
            }
            let [dx, dy] = pad
                .all("at")
                .next()
                .map(pos)
                .transpose()?
                .unwrap_or_default()
                .map(|v| v as f64);
            parts.entry(r).or_default().push(Pin {
                reference: r,
                number: pad.arg(1),
                net,
                kind: pad.field("pintype"),
                function: pad.field("pinfunction"),
                at: [
                    x + (cos * dx - sin * dy).round() as i64,
                    y + (sin * dx + cos * dy).round() as i64,
                ],
            });
        }
    }
    let mut nets: BTreeMap<&str, Vec<&Pin>> = BTreeMap::new();
    for pin in parts.values().flatten() {
        nets.entry(pin.net).or_default().push(pin)
    }
    for (&net, pins) in &nets {
        let power = |p: &&Pin| p.kind.starts_with("power_in") || supply(p.function);
        if ground(net) || !(supply(net) || pins.iter().any(power)) {
            continue;
        }
        if !pins.iter().any(|p| {
            p.kind.starts_with("power_out")
                || p.reference.starts_with("BT") && matches!(p.function, "+" | "POS" | "1")
        }) {
            let p = pins.iter().find(|p| power(p)).unwrap_or(&pins[0]);
            warnings.push(json!({"kind":"power_without_source","net":net,"xy_nm":p.at,"reference":p.reference,"pin":p.number,"message":format!("{net} has no identified power output. Verify the external or on-board source.")}));
        }
        for cap in pins.iter().filter(|p| {
            p.reference.starts_with('C') && parts[p.reference].iter().any(|q| ground(q.net))
        }) {
            let nearest = pins
                .iter()
                .filter(|p| {
                    p.reference.starts_with('U')
                        && (power(p) || p.kind.starts_with("power_out") || p.function.is_empty())
                })
                .map(|ic| {
                    let d =
                        ((ic.at[0] - cap.at[0]) as f64).hypot((ic.at[1] - cap.at[1]) as f64) / 1e6;
                    (ic, d)
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((ic, d)) = nearest
                && d > 5.
            {
                warnings.push(json!({"kind":"distant_decoupling","net":net,"reference":cap.reference,"xy_nm":cap.at,"ic":ic.reference,"pin":ic.number,"ic_xy_nm":ic.at,"distance_mm":(d*100.).round()/100.,"message":format!("{} is {d:.2} mm from {}.{} on {net}. Review the bypass loop.",cap.reference,ic.reference,ic.number)}));
            }
        }
    }
    for (&r, pads) in &parts {
        if !r.starts_with(['Y', 'X']) {
            continue;
        }
        let mut grounds = BTreeSet::new();
        let mut loads = BTreeSet::new();
        for pin in pads {
            if ground(pin.net) {
                grounds.insert(pin.net);
                continue;
            }
            for c in nets[pin.net]
                .iter()
                .filter(|p| p.reference.starts_with('C'))
            {
                for g in parts[c.reference].iter().filter(|p| ground(p.net)) {
                    grounds.insert(g.net);
                    loads.insert(c.reference);
                }
            }
        }
        if grounds.len() > 1 && !loads.is_empty() {
            warnings.push(json!({"kind":"crystal_ground_mismatch","reference":r,"xy_nm":pads[0].at,"grounds":grounds,"capacitors":loads,"message":format!("{r} and load capacitor network use different grounds: {}",grounds.into_iter().collect::<Vec<_>>().join(", "))}));
        }
    }
    Ok(())
}
struct Region<'a> {
    net: &'a str,
    points: Vec<Mm>,
    lo: Mm,
    hi: Mm,
}
fn cross(a: Mm, b: Mm) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn sub(a: Mm, b: Mm) -> Mm {
    [a[0] - b[0], a[1] - b[1]]
}
// Partition at polygon-edge intersections, including small gaps between pours.
// Midpoint tests use KiCad's fractured contours so cutouts count as voids.
fn discontinuity(a: Mm, b: Mm, regions: &[Region]) -> Option<Mm> {
    let d = sub(b, a);
    let point = |t: f64| [a[0] + t * d[0], a[1] + t * d[1]];
    let mut cuts = vec![0., 1.];
    let mut near = vec![];
    for r in regions {
        if (0..2).any(|i| a[i].min(b[i]) > r.hi[i] || a[i].max(b[i]) < r.lo[i]) {
            continue;
        }
        near.push(r);
        for (&p, &q) in r.points.iter().zip(r.points.iter().cycle().skip(1)) {
            let v = sub(q, p);
            let det = cross(d, v);
            if det.abs() < 1e-13 {
                continue;
            }
            let t = cross(sub(p, a), v) / det;
            let u = cross(sub(p, a), d) / det;
            if (0.0..1.).contains(&t) && (0.0..=1.).contains(&u) {
                cuts.push(t)
            }
        }
    }
    cuts.sort_by(f64::total_cmp);
    let mut last = None;
    for pair in cuts.windows(2) {
        if pair[1] - pair[0] < 1e-9 {
            continue;
        }
        let m = point((pair[0] + pair[1]) / 2.);
        let Some(r) = near.iter().find(|r| zone::inside_f(m, &r.points)) else {
            return Some(m);
        };
        if last.is_some_and(|n| n != r.net) {
            return Some(point(pair[0]));
        }
        last = Some(r.net);
    }
    None
}
fn plane_review(b: &Node, warnings: &mut Vec<Value>) -> Result<()> {
    let layers: Vec<_> = b
        .all("layers")
        .flat_map(|l| &l.kids)
        .map(|l| l.arg(1))
        .filter(|l| l.ends_with(".Cu"))
        .collect();
    let mut planes: BTreeMap<&str, Vec<Region>> = BTreeMap::new();
    for z in b.all("zone") {
        let net = zone::net_name(b, z);
        if !ground(net) && !supply(net) {
            continue;
        }
        for fill in z.all("filled_polygon") {
            let points = zone::polygon(fill);
            if points.len() < 3 {
                continue;
            }
            let lo = [0, 1].map(|i| points.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min));
            let hi = [0, 1].map(|i| {
                points
                    .iter()
                    .map(|p| p[i])
                    .fold(f64::NEG_INFINITY, f64::max)
            });
            planes.entry(fill.field("layer")).or_default().push(Region {
                net,
                points,
                lo,
                hi,
            });
        }
    }
    let mut unreferenced = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for trace in b.all("segment").chain(b.all("arc")) {
        let net = zone::net_name(b, trace);
        if ground(net) || supply(net) {
            continue;
        }
        let side = trace.field("layer");
        let Some(index) = layers.iter().position(|l| *l == side) else {
            continue;
        };
        let read = |key: &str| pos(trace.all(key).next().context("missing trace point")?);
        let (a, b) = (read("start")?, read("end")?);
        if !layers
            .iter()
            .enumerate()
            .any(|(i, l)| i.abs_diff(index) == 1 && planes.contains_key(l))
        {
            if unreferenced.insert(side) {
                warnings.push(json!({"kind":"no_reference_plane","layer":side,"net":net,"xy_nm":a,"message":format!("No adjacent filled ground or supply zone identified for {side}. Check signal return paths manually.")}));
            }
            continue;
        }
        let mut path = vec![a];
        if trace.tag() == "arc" {
            path.extend(outline::arc(a, read("mid")?, b)?)
        } else {
            path.push(b)
        }
        for (i, &layer) in layers.iter().enumerate() {
            if i.abs_diff(index) != 1 || seen.contains(&(net, side, layer)) {
                continue;
            }
            let Some(regions) = planes.get(layer) else {
                continue;
            };
            let mm = |p: Point| p.map(|x| x as f64 / 1e6);
            if let Some(at) = path
                .windows(2)
                .find_map(|s| discontinuity(mm(s[0]), mm(s[1]), regions))
            {
                seen.insert((net, side, layer));
                warnings.push(json!({"kind":"reference_plane_gap","net":net,"layer":side,"reference_layer":layer,"xy_nm":at.map(|x|(x*1e6).round() as i64),"track":trace.field("uuid"),"message":format!("{net} on {side} crosses a gap or split in {layer} reference copper. Review the return path.")}));
            }
        }
    }
    Ok(())
}

pub fn electrical_review(text: &str) -> Result<Vec<Value>> {
    let b = root(text)?;
    let mut warnings = vec![];
    pad_review(&b, &mut warnings)?;
    plane_review(&b, &mut warnings)?;
    Ok(warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn component_advisories_follow_pin_numbers_and_positions() -> Result<()> {
        let text = r#"(kicad_pcb
      (footprint "IC" (at 10 10 90)(property "Reference" "U1")(pad "4" smd rect(at 1 0)(net "VCC")(pintype "power_in")))
      (footprint "Bypass" (at 16 9)(property "Reference" "C1")(pad "1" smd rect(at 0 0)(net "VCC"))(pad "2" smd rect(at 0 1)(net "DGND")))
      (footprint "Crystal" (at 22 15)(property "Reference" "Y1")(pad "1" smd rect(at 0 0)(net "XI"))(pad "2" smd rect(at 1 0)(net "XO")))
      (footprint "Load" (at 20 15)(property "Reference" "C2")(pad "1" smd rect(at 0 0)(net "XI"))(pad "2" smd rect(at 0 1)(net "AGND")))
      (footprint "Load" (at 25 15)(property "Reference" "C3")(pad "1" smd rect(at 0 0)(net "XO"))(pad "2" smd rect(at 0 1)(net "DGND"))))"#;
        let results = electrical_review(text)?;
        assert_eq!(results.len(), 3);
        assert_eq!(results[0]["kind"], "power_without_source");
        assert_eq!(results[1]["distance_mm"], 6.);
        assert_eq!(results[1]["ic_xy_nm"], json!([10000000, 9000000]));
        assert_eq!(results[2]["kind"], "crystal_ground_mismatch");
        assert_eq!(results[2]["grounds"], json!(["AGND", "DGND"]));
        assert!(results.iter().all(|w| w["xy_nm"].is_array()));
        let good = text
            .replace("power_in", "power_out")
            .replace("16 9", "12 9")
            .replace("AGND", "DGND");
        assert!(electrical_review(&good)?.is_empty());
        Ok(())
    }
    #[test]
    fn detects_submillimetre_void_split_and_missing_plane() -> Result<()> {
        let design = r#"(kicad_pcb (layers (0 "F.Cu" signal)(4 "In1.Cu" signal)(6 "In2.Cu" signal)(2 "B.Cu" signal))
      (segment(start 1 1)(end 9 1)(layer "F.Cu")(net "XTI"))
      (zone(net "DGND")(filled_polygon(layer "In1.Cu")(pts(xy 0 0)(xy 5 0)(xy 5 2)(xy 0 2))))
      (zone(net "AGND")(filled_polygon(layer "In1.Cu")(pts(xy 5.02 0)(xy 10 0)(xy 10 2)(xy 5.02 2)))))"#;
        let warnings = electrical_review(design)?;
        assert_eq!(warnings[0]["kind"], "reference_plane_gap");
        assert_eq!(warnings[0]["xy_nm"], json!([5010000, 1000000]));
        let touching = design.replace("5.02", "5");
        assert_eq!(
            electrical_review(&touching)?[0]["kind"],
            "reference_plane_gap"
        );
        assert!(electrical_review(&touching.replace("AGND", "DGND"))?.is_empty());
        assert_eq!(
            electrical_review(&design.replace("(layer \"In1.Cu\")", "(layer \"B.Cu\")"))?[0]["kind"],
            "no_reference_plane"
        );
        Ok(())
    }
}
