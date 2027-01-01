//! Where parts should stand with regard to noise. Parts are sorted by what their
//! nets, pins and names say, so this is advice and never stops a save.
use super::*;
use crate::board::review::{ground, supply};
use std::collections::{BTreeMap, BTreeSet};

/// Room between a noisy and a sensitive part, less on a small board.
const APART_MM: f64 = 10.;
/// How far a capacitor may be from the supply pin it serves.
const DECOUPLE_MM: f64 = 3.;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Role {
    Connector,
    Noisy,
    Sensitive,
    Power,
    Other,
}
struct Pad<'a> {
    at: [f64; 2],
    net: &'a str,
}
struct Part<'a> {
    id: &'a str,
    name: &'a str,
    role: Role,
    why: String,
    back: bool,
    /// Turned into board coordinates, in mm from the anchor.
    lo: [f64; 2],
    hi: [f64; 2],
    at: [f64; 2],
    pads: Vec<Pad<'a>>,
    /// Stays where it is: locked, at the edge, or without nets.
    fixed: bool,
}
impl Part<'_> {
    fn room(&self, at: [f64; 2]) -> [[f64; 2]; 2] {
        [
            [0, 1].map(|i| at[i] + self.lo[i]),
            [0, 1].map(|i| at[i] + self.hi[i]),
        ]
    }
}
/// The gap between two rectangles, 0 when they touch.
fn gap(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> f64 {
    let d = [0, 1].map(|i| (a[0][i] - b[1][i]).max(b[0][i] - a[1][i]).max(0.));
    d[0].hypot(d[1])
}
fn short(net: &str) -> String {
    net.rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase()
}
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_uppercase)
        .collect()
}
/// Letters of a word without its number, such as AIN for AIN3.
fn stem(word: &str) -> &str {
    word.trim_end_matches(|c: char| c.is_ascii_digit())
}
fn rail(net: &str) -> bool {
    net.is_empty() || net.starts_with("unconnected-") || ground(net) || supply(net)
}
fn analog(net: &str) -> bool {
    const NAMES: [&str; 14] = [
        "ADC", "AIN", "AOUT", "AUDIO", "MIC", "VREF", "AREF", "SENSE", "SENS", "NTC", "TEMP",
        "ANT", "RF", "ANALOG",
    ];
    !net.starts_with("unconnected-") && words(&short(net)).iter().any(|w| NAMES.contains(&stem(w)))
}
/// Pins of a switching regulator that carry its fast edges.
fn switching(function: &str) -> bool {
    words(function)
        .iter()
        .any(|w| matches!(stem(w), "SW" | "LX" | "PH" | "BST" | "BOOST"))
}

fn read<'a>(b: &Node<'a>) -> Result<Vec<Part<'a>>> {
    struct Raw<'a> {
        letters: &'a str,
        text: Vec<String>,
        pins: Vec<(&'a str, &'a str, &'a str)>,
    }
    let (mut parts, mut raw) = (vec![], vec![]);
    let limits = layout::outline_area(b).ok();
    for f in b.all("footprint") {
        let get = |k: &str| {
            f.all("property")
                .find(|p| p.arg(1) == k)
                .map_or("", |p| p.arg(2))
        };
        let pose = f.all("at").next().context("missing footprint pose")?;
        let (at, angle) = (pos(pose)?, degrees(pose)?);
        let corners = match Bounds::courtyard(f) {
            Ok(c) => [c.lo, c.hi, [c.lo[0], c.hi[1]], [c.hi[0], c.lo[1]]]
                .map(|p| turned(p, angle))
                .to_vec(),
            Err(_) => match Bounds::occupied(f)? {
                Some(c) => [c.lo, c.hi].map(|p| [p[0] - at[0], p[1] - at[1]]).to_vec(),
                None => continue,
            },
        };
        let edge = |high: bool, i: usize| {
            let v = corners.iter().map(|p| p[i] as f64 / 1e6);
            if high {
                v.fold(f64::NEG_INFINITY, f64::max)
            } else {
                v.fold(f64::INFINITY, f64::min)
            }
        };
        let (mut pads, mut pins) = (vec![], vec![]);
        for p in f.all("pad") {
            let net = zone::net_name(b, p);
            let Some(q) = p.all("at").next().filter(|_| !net.is_empty()) else {
                continue;
            };
            let [x, y] = turned(pos(q)?, angle);
            pads.push(Pad {
                at: [x as f64 / 1e6, y as f64 / 1e6],
                net,
            });
            pins.push((net, p.field("pinfunction"), p.field("pintype")));
        }
        let name = get("Reference");
        let (lo, hi) = (
            [0, 1].map(|i| edge(false, i)),
            [0, 1].map(|i| edge(true, i)),
        );
        let here = at.map(|v| v as f64 / 1e6);
        let at_edge = limits.is_some_and(|l| {
            (0..2).any(|i| {
                here[i] + lo[i] < l[i][0] as f64 / 1e6 + 0.2
                    || here[i] + hi[i] > l[i][1] as f64 / 1e6 - 0.2
            })
        });
        let id = f.field("uuid");
        raw.push(Raw {
            letters: name.trim_end_matches(|c: char| c.is_ascii_digit()),
            text: words(&format!(
                "{} {} {}",
                f.arg(1),
                get("Value"),
                get("Description")
            )),
            pins,
        });
        parts.push(Part {
            id,
            name,
            role: Role::Other,
            why: String::new(),
            back: f.field("layer") == "B.Cu",
            lo,
            hi,
            at: here,
            fixed: locked(f)
                || has_outline(f)
                || at_edge
                || pads.is_empty()
                || b.all("group").any(|g| g.s.contains(id)),
            pads,
        });
    }
    // Nets with fast edges: at a switch pin, or between a coil and a transistor or diode.
    let on = |r: &Raw<'a>, net: &str| r.pins.iter().any(|p| p.0 == net);
    let mut fast: BTreeMap<&str, &str> = BTreeMap::new();
    for (r, p) in raw.iter().zip(&parts) {
        for (net, function, _) in &r.pins {
            let coil = raw.iter().any(|o| o.letters == "L" && on(o, net));
            if !rail(net)
                && coil
                && (r.letters == "U" && switching(function) || matches!(r.letters, "Q" | "D"))
            {
                fast.insert(net, p.name);
            }
        }
    }
    for (r, p) in raw.iter().zip(&mut parts) {
        let has = |list: &[&str]| r.text.iter().any(|w| list.contains(&w.as_str()));
        let node = r.pins.iter().find(|x| fast.contains_key(x.0));
        let signal = r.pins.iter().find(|x| analog(x.0));
        let amplifier = r.pins.iter().any(|x| x.1 == "+") && r.pins.iter().any(|x| x.1 == "-");
        let (role, why) =
            if matches!(r.letters, "J" | "P" | "CN" | "USB" | "X") && !has(&["CRYSTAL"]) {
                (Role::Connector, "a connector".to_owned())
            } else if let Some(x) = node {
                (
                    Role::Noisy,
                    format!("it is on the switching net {}", short(x.0)),
                )
            } else if matches!(r.letters, "K" | "M" | "LS" | "BZ") {
                (Role::Noisy, "it is a relay, motor or buzzer".into())
            } else if matches!(r.letters, "Y" | "X") || has(&["CRYSTAL"]) {
                (Role::Sensitive, "it is a crystal".into())
            } else if matches!(r.letters, "AE" | "ANT" | "TH" | "RT" | "MK") {
                (
                    Role::Sensitive,
                    "it is an antenna, a temperature sensor or a microphone".into(),
                )
            } else if r.letters == "U"
                && (amplifier || has(&["SENSOR", "AMPLIFIER", "ADC", "MICROPHONE", "OPAMP"]))
            {
                (
                    Role::Sensitive,
                    "it measures or amplifies small signals".into(),
                )
            } else if let Some(x) = signal.filter(|_| r.letters != "U" && r.pins.len() <= 4) {
                (
                    Role::Sensitive,
                    format!("it is on the analog net {}", short(x.0)),
                )
            } else if r.letters == "F"
                || r.letters == "U" && r.pins.iter().any(|x| x.2.starts_with("power_out"))
            {
                (Role::Power, "it protects or supplies a rail".into())
            } else {
                (Role::Other, String::new())
            };
        (p.role, p.why) = (role, why);
    }
    Ok(parts)
}
/// Parts on one signal belong together, such as an amplifier and its feedback.
fn related(a: &Part, b: &Part) -> bool {
    a.pads
        .iter()
        .any(|p| !rail(p.net) && b.pads.iter().any(|q| q.net == p.net))
}
/// Noisy and sensitive parts on one side that should stand apart.
fn rivals(parts: &[Part]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for (i, a) in parts.iter().enumerate().filter(|p| p.1.role == Role::Noisy) {
        for (j, b) in parts.iter().enumerate() {
            if b.role == Role::Sensitive && a.back == b.back && !related(a, b) {
                out.push((i, j));
            }
        }
    }
    out
}
fn apart(b: &Node) -> f64 {
    layout::outline_area(b).map_or(APART_MM, |l| {
        let [w, h] = l.map(|[lo, hi]| (hi - lo) as f64 / 1e6);
        (w.hypot(h) / 5.).clamp(3., APART_MM)
    })
}
fn findings(parts: &[Part], need: f64) -> Vec<Value> {
    let mut out: Vec<(f64, Value)> = vec![];
    for (i, j) in rivals(parts) {
        let (a, b) = (&parts[i], &parts[j]);
        let d = gap(a.room(a.at), b.room(b.at));
        if d + 0.05 < need {
            out.push((d, json!({"kind":"noise_near","reference":b.name,"noisy":a.name,"distance_mm":(d*10.).round()/10.,"wanted_mm":(need*10.).round()/10.,
                "xy_nm":b.at.map(|v|(v*1e6).round() as i64),
                "message":format!("{} is {d:.1} mm from {}. {} may be sensitive, because {}. {} may be noisy, because {}. Keep about {need:.0} mm between them, or put a ground area there.",
                    b.name, a.name, b.name, b.why, a.name, a.why)})));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|f| f.1).collect()
}
/// Warnings for the review.
pub fn noise_review(text: &str) -> Result<Vec<Value>> {
    let b = root(text)?;
    Ok(findings(&read(&b)?, apart(&b)))
}

/// What a place costs: long connections, noise next to sensitive parts and
/// capacitors far from the pins they serve. In mm, so that they can be added.
struct Cost<'p, 'a> {
    parts: &'p [Part<'a>],
    rivals: Vec<(usize, usize)>,
    /// A capacitor, the net it supports and the chips on that net.
    caps: BTreeMap<usize, (&'a str, Vec<usize>)>,
    need: f64,
}
impl Cost<'_, '_> {
    fn of(&self, i: usize, at: &[[f64; 2]]) -> f64 {
        let mut cost = 0.;
        let nets: BTreeSet<&str> = self.parts[i].pads.iter().map(|p| p.net).collect();
        for net in nets.into_iter().filter(|n| !rail(n)) {
            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for (p, at) in self.parts.iter().zip(at) {
                for pad in p.pads.iter().filter(|p| p.net == net) {
                    for k in 0..2 {
                        lo[k] = lo[k].min(at[k] + pad.at[k]);
                        hi[k] = hi[k].max(at[k] + pad.at[k]);
                    }
                }
            }
            cost += hi[0] - lo[0] + hi[1] - lo[1];
        }
        for &(a, b) in self.rivals.iter().filter(|r| r.0 == i || r.1 == i) {
            let d = gap(self.parts[a].room(at[a]), self.parts[b].room(at[b]));
            cost += 8. * (self.need + 0.1 - d).max(0.);
        }
        for (&c, (net, chips)) in &self.caps {
            if c == i || chips.contains(&i) {
                cost += 4. * (self.far(c, net, chips, at) - DECOUPLE_MM).max(0.);
            }
        }
        cost
    }
    fn far(&self, c: usize, net: &str, chips: &[usize], at: &[[f64; 2]]) -> f64 {
        let spots = |i: usize| {
            self.parts[i]
                .pads
                .iter()
                .filter(|p| p.net == net)
                .map(move |p| [0, 1].map(|k| at[i][k] + p.at[k]))
                .collect::<Vec<_>>()
        };
        let own = spots(c);
        chips
            .iter()
            .flat_map(|u| spots(*u))
            .flat_map(|q| own.iter().map(move |p| (p[0] - q[0]).hypot(p[1] - q[1])))
            .fold(f64::INFINITY, f64::min)
    }
}
/// Groups, warnings and better places. Only parts with a warning move, and the small
/// parts that belong to them. Nothing moves on a board that has tracks.
pub fn placement_advice(text: &str) -> Result<Value> {
    let b = root(text)?;
    let parts = read(&b)?;
    let need = apart(&b);
    let before = findings(&parts, need);
    let mut groups = json!({"connector":[],"power":[],"noisy":[],"sensitive":[]});
    for p in parts.iter().filter(|p| p.role != Role::Other) {
        let key = format!("{:?}", p.role).to_lowercase();
        groups[key]
            .as_array_mut()
            .unwrap()
            .push(json!({"reference":p.name,"why":p.why}));
    }
    let mut out =
        json!({"groups":groups,"warnings":before,"wanted_mm":need,"moves":[],"after":before.len()});
    if b.all("segment").chain(b.all("arc")).next().is_some() {
        out["note"] = json!(
            "This board has tracks, so no positions are suggested. Move a part by hand, and its tracks follow"
        );
        return Ok(out);
    }
    let mut caps = BTreeMap::new();
    for (i, c) in parts.iter().enumerate() {
        if c.name.starts_with('C') && c.pads.len() == 2 && c.pads.iter().any(|p| ground(p.net)) {
            let Some(pad) = c.pads.iter().find(|p| supply(p.net)) else {
                continue;
            };
            let chips: Vec<usize> = (0..parts.len())
                .filter(|&u| {
                    parts[u].name.starts_with('U') && parts[u].pads.iter().any(|p| p.net == pad.net)
                })
                .collect();
            if !chips.is_empty() {
                caps.insert(i, (pad.net, chips));
            }
        }
    }
    let cost = Cost {
        rivals: rivals(&parts),
        caps,
        need,
        parts: &parts,
    };
    let start: Vec<[f64; 2]> = parts.iter().map(|p| p.at).collect();
    let mut at = start.clone();
    let mut active: BTreeSet<usize> = BTreeSet::new();
    for &(i, j) in &cost.rivals {
        if gap(parts[i].room(at[i]), parts[j].room(at[j])) < need {
            active.extend([i, j]);
        }
    }
    for (&c, (net, chips)) in &cost.caps {
        if cost.far(c, net, chips, &at) > DECOUPLE_MM + 2. {
            active.insert(c);
        }
    }
    for i in active.clone() {
        for (k, p) in parts.iter().enumerate() {
            if p.pads.len() <= 3 && related(&parts[i], p) {
                active.insert(k);
            }
        }
    }
    active.retain(|&i| !parts[i].fixed && parts[i].role != Role::Connector);
    let Ok(limits) = layout::outline_area(&b) else {
        return Ok(out);
    };
    let mut plan = Plan::new(limits);
    plan.round = layout::is_round(&b);
    plan.loops = layout::odd_shape(&b);
    let area = limits.map(|[lo, hi]| [lo as f64 / 1e6, hi as f64 / 1e6]);
    let size = area.map(|[lo, hi]| hi - lo);
    // About 2,500 places at most, on the 0.5 mm grid or coarser.
    let step = ((size[0] * size[1] / 2500.).sqrt() * 2.).ceil().max(1.) / 2.;
    let free = |i: usize, p: [f64; 2], at: &[[f64; 2]]| {
        let room = parts[i].room(p);
        let bounds = Bounds {
            lo: room[0].map(|v| (v * 1e6) as i64),
            hi: room[1].map(|v| (v * 1e6) as i64),
            edge: None,
            overhang: 0,
        };
        plan.free(bounds)
            && parts.iter().enumerate().all(|(k, q)| {
                // Through holes of a part on the other side are in the way as well.
                k == i || gap(room, q.room(at[k])) > if q.back == parts[i].back { 0.25 } else { 0. }
            })
    };
    for _ in 0..4 {
        let mut better = false;
        for &i in &active {
            let now = cost.of(i, &at);
            // A small step is not worth a move.
            let mut best = (now - 1., None);
            let mut trial = at.clone();
            for x in 0..=(size[0] / step) as usize {
                for y in 0..=(size[1] / step) as usize {
                    let p = [area[0][0] + x as f64 * step, area[1][0] + y as f64 * step];
                    trial[i] = p;
                    let c = cost.of(i, &trial);
                    if c < best.0 && free(i, p, &at) {
                        best = (c, Some(p));
                    }
                }
            }
            if let (_, Some(p)) = best {
                at[i] = p;
                better = true;
            }
        }
        if !better {
            break;
        }
    }
    let mut moved = read(&b)?;
    for (p, at) in moved.iter_mut().zip(&at) {
        p.at = *at;
    }
    let after = findings(&moved, need);
    let moves: Vec<Value> = (0..parts.len())
        .filter(|&i| at[i] != start[i])
        .map(|i| {
            let p = &parts[i];
            json!({"id":p.id,"reference":p.name,"x_nm":(at[i][0]*1e6).round() as i64,"y_nm":(at[i][1]*1e6).round() as i64})
        })
        .collect();
    out["after"] = json!(after.len());
    out["moves"] = json!(moves);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn part(name: &str, at: [f64; 2], half: f64, pads: &[(&str, &str, &str)]) -> String {
        let pads: String = pads
            .iter()
            .enumerate()
            .map(|(i, (net, function, kind))| {
                let x = i as f64 * 1.2 - 0.6;
                format!(r#"(pad "{i}" smd rect (at {x} 0) (size 0.6 0.6) (layers "F.Cu") (net "{net}") (pinfunction "{function}") (pintype "{kind}"))"#)
            })
            .collect();
        format!(
            r#"(footprint "X:{name}" (layer "F.Cu") (uuid "{name}") (at {} {}) (property "Reference" "{name}") (fp_rect (start -{half} -{half}) (end {half} {half}) (layer "F.CrtYd")) {pads})"#,
            at[0], at[1]
        )
    }
    /// A buck converter with a crystal and an analog divider right beside the coil.
    fn board(extra: &str) -> String {
        let parts = [
            part(
                "U1",
                [20., 20.],
                2.,
                &[
                    ("VIN", "VIN", "power_in"),
                    ("/SW", "SW", "output"),
                    ("GND", "GND", "power_in"),
                ],
            ),
            part(
                "L1",
                [25., 20.],
                2.,
                &[("/SW", "1", "passive"), ("+3V3", "2", "passive")],
            ),
            part(
                "Y1",
                [29., 20.],
                1.5,
                &[("/XIN", "1", "passive"), ("/XOUT", "2", "passive")],
            ),
            part(
                "U2",
                [48., 20.],
                3.,
                &[
                    ("+3V3", "VDD", "power_in"),
                    ("/XIN", "XIN", "input"),
                    ("/XOUT", "XOUT", "output"),
                    ("/ADC0", "PA0", "input"),
                ],
            ),
            part(
                "R1",
                [25., 24.],
                1.,
                &[("/ADC0", "1", "passive"), ("GND", "2", "passive")],
            ),
            part(
                "C1",
                [15., 35.],
                1.,
                &[("+3V3", "1", "passive"), ("GND", "2", "passive")],
            ),
            part(
                "J1",
                [5., 20.],
                2.,
                &[("VIN", "1", "passive"), ("GND", "2", "passive")],
            ),
        ];
        format!(
            r#"(kicad_pcb (version 20260206) (gr_rect (start 0 0) (end 60 40) (layer "Edge.Cuts")) {} {extra})"#,
            parts.concat()
        )
    }
    #[test]
    fn sorts_parts_and_names_pairs_that_are_too_close() -> Result<()> {
        let v = placement_advice(&board(""))?;
        let names = |k: &str| -> Vec<String> {
            let l = v["groups"][k].as_array().unwrap().iter();
            l.map(|p| p["reference"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(names("noisy"), ["U1", "L1"]);
        assert_eq!(names("sensitive"), ["Y1", "R1"]);
        assert_eq!(names("connector"), ["J1"]);
        let near = noise_review(&board(""))?;
        assert_eq!(near.len(), 4, "{near:?}");
        assert!(
            near[0]["message"]
                .as_str()
                .unwrap()
                .contains("switching net SW")
        );
        Ok(())
    }
    #[test]
    fn suggested_places_are_free_and_solve_the_warnings() -> Result<()> {
        let text = board("");
        let v = placement_advice(&text)?;
        assert_eq!(v["after"], 0, "{v}");
        let moves = v["moves"].as_array().unwrap();
        assert!(
            moves
                .iter()
                .all(|m| !["J1", "U2"].contains(&m["reference"].as_str().unwrap()))
        );
        let poses: Vec<_> = moves
            .iter()
            .map(|m| {
                (
                    m["id"].as_str().unwrap(),
                    [m["x_nm"].as_i64().unwrap(), m["y_nm"].as_i64().unwrap()],
                    0,
                )
            })
            .collect();
        let made = edit_pcb(&text, &poses, &[], &[], || anyhow::bail!("no new items"))?;
        assert!(noise_review(&made)?.is_empty());
        let n = root(&made)?;
        let parts = read(&n)?;
        for (i, a) in parts.iter().enumerate() {
            for b in &parts[i + 1..] {
                assert!(
                    gap(a.room(a.at), b.room(b.at)) > 0.,
                    "{} on {}",
                    a.name,
                    b.name
                );
            }
        }
        // Again there is nothing left to do.
        assert_eq!(placement_advice(&made)?["moves"], json!([]));
        Ok(())
    }
    #[test]
    fn a_routed_board_gets_warnings_only() -> Result<()> {
        let v = placement_advice(&board(
            r#"(segment (start 1 1) (end 2 2) (width 0.2) (layer "F.Cu") (net "GND"))"#,
        ))?;
        assert!(v["moves"] == json!([]) && !v["warnings"].as_array().unwrap().is_empty());
        assert!(v["note"].as_str().unwrap().contains("has tracks"));
        Ok(())
    }
}
