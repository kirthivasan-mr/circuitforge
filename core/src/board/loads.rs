//! Track current and part heat estimates from loads the designer states.
//! Nothing is guessed: a net or part without a stated load is listed as unknown.
//! Track widths follow the IPC-2221 formula I = k * dT^0.44 * A^0.725.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

type Mm = [f64; 2];
const MIL: f64 = 0.0254;
const OUTER: f64 = 0.048;
const INNER: f64 = 0.024;
/// Copper plated inside a via hole.
const PLATING_MM: f64 = 0.02;
const COPPER_MM: f64 = 0.035;
/// Vias closer than this share the current of one layer change.
const VIA_GROUP_MM: f64 = 5.;
/// Copper further from a part than this barely helps to cool it.
const SPREAD_MM: f64 = 25.;
/// Board surface in cm2 that sheds 1 W per degree, both faces in still air at
/// about 10 W/(m2 K).
const COOLING: f64 = 500.;
const BOARD_RISE_C: f64 = 40.;
/// Parts below this run cool without copper of their own.
const LOW_W: f64 = 0.25;
/// Largest temperature step to accept across the vias to another layer.
const VIA_STEP_C: f64 = 20.;

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
pub struct Loads {
    /// Continuous current per net in ampere. 0 means negligible.
    #[serde(default)]
    pub currents_a: BTreeMap<String, f64>,
    /// Heat per part in watt. 0 means negligible.
    #[serde(default)]
    pub power_w: BTreeMap<String, f64>,
    /// Allowed warming of a track above its surroundings.
    #[serde(default)]
    pub temp_rise_c: Option<f64>,
    /// Voltage per net to ground, where the name does not say it.
    #[serde(default)]
    pub voltages_v: BTreeMap<String, f64>,
}
impl Loads {
    pub fn is_empty(&self) -> bool {
        self.currents_a.is_empty() && self.power_w.is_empty() && self.voltages_v.is_empty()
    }
    /// Add stated loads. Nets match by full name, or by a unique last part
    /// such as VCC for /VCC.
    pub fn merge(&mut self, text: &str, new: &Loads) -> Result<()> {
        let b = root(text)?;
        let nets = b.net_names();
        let full = |name: &String| -> Result<String> {
            let short: Vec<_> = nets
                .iter()
                .filter(|n| n.rsplit('/').next() == Some(name))
                .collect();
            let net = if nets.contains(&name.as_str()) {
                name.as_str()
            } else {
                ensure!(
                    short.len() == 1,
                    "unknown or ambiguous net {name}, use one of: {}",
                    nets.iter()
                        .filter(|n| !n.is_empty() && !n.starts_with("unconnected-"))
                        .take(40)
                        .copied()
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                short[0]
            };
            Ok(net.to_owned())
        };
        for (name, amps) in &new.currents_a {
            ensure!(
                (0. ..=100.).contains(amps),
                "current of {name} must be 0 to 100 A"
            );
            self.currents_a.insert(full(name)?, *amps);
        }
        for (name, volts) in &new.voltages_v {
            ensure!(
                volts.abs() <= 1000.,
                "voltage of {name} must be -1000 to 1000 V"
            );
            self.voltages_v.insert(full(name)?, *volts);
        }
        for (part, watts) in &new.power_w {
            ensure!(
                (0. ..=100.).contains(watts),
                "power of {part} must be 0 to 100 W"
            );
            ensure!(
                b.all("footprint").any(|f| property(f, "Reference") == part),
                "unknown part {part}"
            );
            self.power_w.insert(part.clone(), *watts);
        }
        if let Some(rise) = new.temp_rise_c {
            ensure!((1. ..=100.).contains(&rise), "temp_rise_c must be 1 to 100");
            self.temp_rise_c = Some(rise);
        }
        Ok(())
    }
}
fn property<'a>(f: &Node<'a>, key: &str) -> &'a str {
    f.all("property")
        .find(|p| p.arg(1) == key)
        .map_or("", |p| p.arg(2))
}
fn mm(n: &Node, key: &str) -> Result<Mm> {
    Ok(pos(n.all(key).next().context("missing position")?)?.map(|v| v as f64 / 1e6))
}
fn nm(p: Mm) -> [i64; 2] {
    p.map(|v| (v * 1e6).round() as i64)
}
fn number(n: &Node, key: &str) -> f64 {
    n.field(key).parse().unwrap_or(0.)
}
fn dist(a: Mm, b: Mm) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn round(v: f64, digits: i32) -> f64 {
    let f = 10f64.powi(digits);
    (v * f).round() / f
}
/// Ampere a conductor of this cross-section carries for the given rise.
fn capacity(area_mm2: f64, rise: f64, k: f64) -> f64 {
    k * rise.powf(0.44) * (area_mm2 / (MIL * MIL)).powf(0.725)
}
fn needed_width(amps: f64, rise: f64, copper: f64, k: f64) -> f64 {
    (amps / (k * rise.powf(0.44))).powf(1. / 0.725) * MIL * MIL / copper
}
fn side(layer: &str) -> f64 {
    if matches!(layer, "F.Cu" | "B.Cu") {
        OUTER
    } else {
        INNER
    }
}
fn via_capacity(drill: f64, rise: f64) -> f64 {
    let area = std::f64::consts::PI * (drill + PLATING_MM) * PLATING_MM;
    capacity(area, rise, INNER)
}
struct Fill<'a> {
    net: &'a str,
    layer: &'a str,
    points: Vec<Mm>,
    lo: Mm,
    hi: Mm,
}
impl Fill<'_> {
    fn has(&self, p: Mm) -> bool {
        (0..2).all(|i| p[i] >= self.lo[i] && p[i] <= self.hi[i]) && zone::inside_f(p, &self.points)
    }
    fn touches(&self, p: Mm, r: f64) -> bool {
        (0..2).all(|i| p[i] + r >= self.lo[i] && p[i] - r <= self.hi[i])
            && (self.has(p) || zone::touches_disk(p, r, &self.points))
    }
}
struct Pad<'a> {
    net: &'a str,
    at: Mm,
    reach: f64,
    through: bool,
}
struct Via<'a> {
    net: &'a str,
    at: Mm,
    size: f64,
    drill: f64,
}

/// Nets that carry supply or ground current, from their names and pin types.
fn power_nets<'a>(b: &Node<'a>) -> BTreeSet<&'a str> {
    let mut nets = BTreeSet::new();
    for f in b.all("footprint") {
        let battery = property(f, "Reference").starts_with("BT");
        for p in f.all("pad") {
            let net = zone::net_name(b, p);
            if !net.is_empty()
                && !net.starts_with("unconnected-")
                && (battery
                    || review::ground(net)
                    || review::supply(net)
                    || p.field("pintype").starts_with("power_"))
            {
                nets.insert(net);
            }
        }
    }
    nets
}
/// Width to use for a current, rounded up to 0.05 mm and never below 0.25 mm.
fn suggested(amps: f64, rise: f64, k: f64) -> f64 {
    ((needed_width(amps, rise, COPPER_MM, k) * 20. - 1e-6).ceil() / 20.).max(0.25)
}
/// Track widths for the power nets, for use before routing.
pub fn track_widths(text: &str, loads: &Loads) -> Result<Value> {
    let b = root(text)?;
    let rise = loads.temp_rise_c.unwrap_or(10.);
    let mut missing = vec![];
    let mut widths = vec![];
    let mut nets = power_nets(&b);
    let known = b.net_names();
    nets.extend(
        loads
            .currents_a
            .keys()
            .filter_map(|n| known.iter().find(|k| *k == n)),
    );
    for net in nets {
        let ground = review::ground(net);
        let Some(&amps) = loads.currents_a.get(net) else {
            missing.push(net);
            if ground {
                widths
                    .push(json!({"net":net,"advice":"Use a ground pour instead of long tracks."}));
            }
            continue;
        };
        let nm = |k: f64| (suggested(amps, rise, k) * 1e6).round() as i64;
        let mut item = json!({"net":net,"current_a":amps,"outer_width_nm":nm(OUTER),"inner_width_nm":nm(INNER)});
        if ground {
            item["advice"] = json!("Use a ground pour instead of long tracks.");
        } else if suggested(amps, rise, OUTER) > 2. {
            item["advice"] =
                json!("Use a pour on this net. A track this wide does not fit most pads.");
        }
        widths.push(item);
    }
    Ok(json!({
        "nets":widths,"missing_currents":missing,
        "note":format!("IPC-2221, {COPPER_MM} mm copper, {rise} °C track warming. State the continuous current of the nets in missing_currents with currents_a. Use the suggested width, or give the user a reason for a wider one.")
    }))
}
/// Tracks much wider than their current or their pad needs. Advice only: a wide
/// track can be right, but then someone should know why.
pub fn wide_tracks(text: &str, loads: &Loads) -> Result<Vec<Value>> {
    const WIDE_MM: f64 = 1.;
    let b = root(text)?;
    let rise = loads.temp_rise_c.unwrap_or(10.);
    let poured: BTreeSet<&str> = b.all("zone").map(|z| zone::net_name(&b, z)).collect();
    let mut pads = vec![];
    for f in b.all("footprint") {
        let pose = f.all("at").next().context("missing footprint pose")?;
        let origin = pos(pose)?.map(|v| v as f64 / 1e6);
        let (sin, cos) = (-pose.arg(3).parse::<f64>().unwrap_or(0.))
            .to_radians()
            .sin_cos();
        for p in f.all("pad") {
            let (Some(at), Some(size)) = (p.all("at").next(), p.all("size").next()) else {
                continue;
            };
            let [x, y] = pos(at)?.map(|v| v as f64 / 1e6);
            let side = |i| size.arg(i).parse::<f64>().unwrap_or(0.);
            pads.push((
                zone::net_name(&b, p),
                [origin[0] + cos * x - sin * y, origin[1] + sin * x + cos * y],
                side(1).min(side(2)),
                format!("{}.{}", property(f, "Reference"), p.arg(1)),
            ));
        }
    }
    let mut widest: BTreeMap<(&str, &str), (f64, Mm, Option<String>)> = BTreeMap::new();
    for t in b.all("segment") {
        let (net, layer, width) = (zone::net_name(&b, t), t.field("layer"), number(t, "width"));
        if width + 1e-9 < WIDE_MM {
            continue;
        }
        let ends = [mm(t, "start")?, mm(t, "end")?];
        let pad = pads
            .iter()
            .find(|(n, at, small, _)| {
                *n == net && width > small * 1.5 && ends.iter().any(|e| dist(*e, *at) < small / 2.)
            })
            .map(|(_, _, small, name)| format!("{name} is only {small} mm wide"));
        let entry = widest.entry((net, layer)).or_insert((0., ends[0], None));
        if width > entry.0 {
            (entry.0, entry.1) = (width, ends[0]);
        }
        if entry.2.is_none() {
            entry.2 = pad;
        }
    }
    let mut out = vec![];
    for ((net, layer), (width, at, pad)) in widest {
        let mut reasons = vec![];
        let amps = loads.currents_a.get(net);
        let need = amps.map(|a| suggested(*a, rise, side(layer)));
        match need {
            Some(need) if width > (2.5 * need).max(need + 0.6) => reasons.push(format!(
                "{} A needs about {need:.2} mm",
                amps.copied().unwrap_or_default()
            )),
            None => reasons.push("no current is stated for this net".into()),
            _ => (),
        }
        if review::ground(net) && !poured.contains(net) {
            reasons.push("a ground pour is better than wide ground tracks".into());
        }
        reasons.extend(pad.map(|p| format!("pad {p}")));
        if !reasons.is_empty() {
            out.push(json!({
                "kind":"wide_track","net":net,"layer":layer,"xy_nm":nm(at),"width_mm":width,"needed_mm":need,
                "message":format!("{net} uses a {width} mm track on {layer}: {}. Narrow it, use a pour, or say why it is this wide.", reasons.join(", "))
            }));
        }
    }
    Ok(out)
}

/// `findings` hold what the stated loads break. `nets` and `parts` list each
/// checked load, `unknown` what still needs a number.
pub fn load_review(text: &str, loads: &Loads) -> Result<Value> {
    let b = root(text)?;
    let rise = loads.temp_rise_c.unwrap_or(10.);
    let mut findings = vec![];

    let stack: BTreeMap<&str, f64> = b
        .all("setup")
        .flat_map(|s| s.all("stackup"))
        .flat_map(|s| s.all("layer"))
        .filter(|l| l.arg(1).ends_with(".Cu"))
        .map(|l| (l.arg(1), number(l, "thickness")))
        .filter(|(_, t)| *t > 0.)
        .collect();
    let copper = |layer: &str| stack.get(layer).copied().unwrap_or(COPPER_MM);

    let mut fills = vec![];
    for z in b.all("zone") {
        let net = zone::net_name(&b, z);
        for f in z.all("filled_polygon") {
            let points = zone::polygon(f);
            if points.len() < 3 {
                continue;
            }
            let bound = |i: usize, pick: fn(f64, f64) -> f64, start: f64| {
                points.iter().map(|p| p[i]).fold(start, pick)
            };
            fills.push(Fill {
                net,
                layer: f.field("layer"),
                lo: [0, 1].map(|i| bound(i, f64::min, f64::INFINITY)),
                hi: [0, 1].map(|i| bound(i, f64::max, f64::NEG_INFINITY)),
                points,
            });
        }
    }
    let mut vias = vec![];
    for v in b.all("via") {
        vias.push(Via {
            net: zone::net_name(&b, v),
            at: mm(v, "at")?,
            size: number(v, "size"),
            drill: number(v, "drill"),
        });
    }

    let mut nets = vec![];
    for (net, &amps) in &loads.currents_a {
        if amps == 0. {
            continue;
        }
        let mut narrowest: Option<f64> = None;
        let mut widest_need = 0f64;
        // One finding per layer, at its narrowest track.
        let mut under: BTreeMap<&str, (f64, Mm, f64, Vec<Value>, usize)> = BTreeMap::new();
        for t in b.all("segment").chain(b.all("arc")) {
            if zone::net_name(&b, t) != net {
                continue;
            }
            let (layer, width) = (t.field("layer"), number(t, "width"));
            let need = needed_width(amps, rise, copper(layer), side(layer));
            narrowest = Some(narrowest.map_or(width, |w| w.min(width)));
            widest_need = widest_need.max(need);
            if width + 1e-6 >= need {
                continue;
            }
            let (from, to) = (mm(t, "start")?, mm(t, "end")?);
            let along = |k: f64| [0, 1].map(|i| from[i] + k * (to[i] - from[i]));
            // A pour of the same net over the whole track carries the current.
            let covered = t.tag() == "segment"
                && [0., 0.25, 0.5, 0.75, 1.].iter().all(|&k| {
                    fills
                        .iter()
                        .any(|f| f.net == net && f.layer == layer && f.has(along(k)))
                });
            if covered {
                continue;
            }
            // Round up to 0.01 mm so the suggested width passes this check.
            let target = (need * 100. - 1e-6).ceil() / 100.;
            let entry = under
                .entry(layer)
                .or_insert_with(|| (f64::INFINITY, [0.; 2], target, vec![], 0));
            if width < entry.0 {
                entry.0 = width;
                entry.1 = if t.tag() == "arc" {
                    mm(t, "mid")?
                } else {
                    along(0.5)
                };
            }
            entry.4 += 1;
            if t.tag() == "segment" && target <= 10. && entry.3.len() < 50 {
                entry
                    .3
                    .push(json!({"id":t.field("uuid"),"width_nm":(target * 1e6).round() as i64}));
            }
        }
        let clean = under.is_empty();
        for (layer, (width, at, target, tracks, count)) in under {
            findings.push(json!({
                "kind":"narrow_track","net":net,"layer":layer,"xy_nm":nm(at),
                "current_a":amps,"width_mm":width,"needed_mm":target,"tracks":count,
                "fix":{"copper":{"tracks":tracks}},
                "message":format!("{net} carries {amps} A but {count} track(s) on {layer} are as narrow as {width} mm. About {target:.2} mm keeps warming under {rise} °C. Widen them or add a pour. Branches known to carry less can stay.")
            }));
        }
        // Layer changes. A net with a pour shares its current among all vias,
        // otherwise each group of nearby vias carries the full current.
        let own: Vec<&Via> = vias.iter().filter(|v| v.net == net).collect();
        let poured = fills.iter().any(|f| f.net == net);
        let mut groups: Vec<Vec<&Via>> = vec![];
        for v in &own {
            let near = |g: &Vec<&Via>| g.iter().any(|o| dist(o.at, v.at) <= VIA_GROUP_MM);
            let (mut joined, rest): (Vec<_>, Vec<_>) =
                groups.into_iter().partition(|g| poured || near(g));
            groups = rest;
            let mut group: Vec<&Via> = joined.drain(..).flatten().collect();
            group.push(v);
            groups.push(group);
        }
        let mut weakest: Option<f64> = None;
        for g in &groups {
            let total: f64 = g.iter().map(|v| via_capacity(v.drill, rise)).sum();
            weakest = Some(weakest.map_or(total, |w| w.min(total)));
            if total >= amps {
                continue;
            }
            let each = total / g.len() as f64;
            let need = (amps / each).ceil() as usize;
            findings.push(json!({
                "kind":"few_vias","net":net,"xy_nm":nm(g[0].at),"current_a":amps,
                "vias":g.len(),"needed":need,"capacity_a":round(total, 2),
                "message":format!("{net} carries {amps} A through {} via(s) good for about {total:.2} A. Use about {need} of this size, side by side.", g.len())
            }));
        }
        nets.push(json!({
            "net":net,"current_a":amps,"needed_mm":round(widest_need, 3),
            "narrowest_mm":narrowest,"has_pour":poured,"vias":own.len(),
            "via_capacity_a":weakest.map(|w| round(w, 2)),"tracks_ok":clean
        }));
    }

    let mut parts = vec![];
    let mut hot_unknown = BTreeSet::new();
    let mut ratings = vec![];
    let mut power_nets = power_nets(&b);
    for f in b.all("footprint") {
        let r = property(f, "Reference");
        let layer = f.field("layer");
        let pose = f.all("at").next().context("missing footprint pose")?;
        let origin = pos(pose)?.map(|v| v as f64 / 1e6);
        let (sin, cos) = (-pose.arg(3).parse::<f64>().unwrap_or(0.))
            .to_radians()
            .sin_cos();
        let mut pads = vec![];
        for p in f.all("pad") {
            let net = zone::net_name(&b, p);
            if net.is_empty() || net.starts_with("unconnected-") {
                continue;
            }
            let [x, y] = p
                .all("at")
                .next()
                .map(pos)
                .transpose()?
                .unwrap_or_default()
                .map(|v| v as f64 / 1e6);
            let size = p.all("size").next();
            let size = |i| size.map_or(0., |s| s.arg(i).parse::<f64>().unwrap_or(0.));
            pads.push(Pad {
                net,
                at: [origin[0] + cos * x - sin * y, origin[1] + sin * x + cos * y],
                // Reaches over the thermal gap when a pour only has spokes here.
                reach: size(1).max(size(2)) / 2.,
                through: p.arg(2).contains("thru"),
            });
        }
        if pads.is_empty() {
            continue;
        }
        let rating = |key: &str, unit| value::parse(property(f, key), unit).filter(|v| *v > 0.);
        if let Some(amps) = rating("Current", "A") {
            let on: BTreeSet<_> = pads.iter().map(|p| p.net).collect();
            if on.iter().any(|n| !loads.currents_a.contains_key(*n)) {
                ratings.push(json!({"reference":r,"rated_a":amps,"nets":on}));
            }
        }
        let Some(&watts) = loads.power_w.get(r) else {
            if r.starts_with(['U', 'Q', 'D', 'L', 'T']) {
                hot_unknown.insert(r);
            }
            continue;
        };
        if watts == 0. {
            continue;
        }
        let limit = rating("Power", "W");
        if let Some(limit) = limit.filter(|l| watts > *l) {
            findings.push(json!({
                "kind":"over_rating","reference":r,"xy_nm":nm(origin),"power_w":watts,"rated_w":limit,
                "message":format!("{r} turns {watts} W into heat but is rated {limit} W. Choose a larger part.")
            }));
        }
        if watts < LOW_W {
            parts.push(json!({"reference":r,"power_w":watts,"status":"low"}));
            continue;
        }
        // Pours joined to the part's pads on its own side, and pours on other
        // layers reached by through pads or by vias next to the pads.
        let mut near_vias: Vec<usize> = vec![];
        let mut through = false;
        let mut own = vec![];
        let mut other = vec![];
        for fill in &fills {
            let joined = |on_layer: bool| {
                pads.iter().any(|p| {
                    p.net == fill.net && (on_layer || p.through) && fill.touches(p.at, p.reach)
                })
            };
            if fill.layer == layer && joined(true) {
                own.push(fill);
            } else if fill.layer != layer && joined(false) {
                through = true;
                other.push(fill);
            } else if fill.layer != layer {
                let links: Vec<usize> = (0..vias.len())
                    .filter(|&i| {
                        let v = &vias[i];
                        v.net == fill.net
                            && fill.touches(v.at, v.size / 2.)
                            && pads
                                .iter()
                                .any(|p| p.net == v.net && dist(p.at, v.at) <= VIA_GROUP_MM)
                    })
                    .collect();
                if !links.is_empty() {
                    near_vias.extend(links);
                    other.push(fill);
                }
            }
        }
        near_vias.sort_unstable();
        near_vias.dedup();
        let center = [0, 1].map(|i| pads.iter().map(|p| p.at[i]).sum::<f64>() / pads.len() as f64);
        let area = |sets: &[&[&Fill]]| {
            let step = 0.5;
            let n = (SPREAD_MM / step) as i32;
            let hits = (-n..=n)
                .flat_map(|i| (-n..=n).map(move |j| (i, j)))
                .filter(|(i, j)| i * i + j * j <= n * n)
                .filter(|&(i, j)| {
                    let p = [center[0] + i as f64 * step, center[1] + j as f64 * step];
                    sets.iter().any(|s| s.iter().any(|f| f.has(p)))
                })
                .count();
            hits as f64 * step * step / 100.
        };
        let same = area(&[&own]);
        let total = if other.is_empty() {
            same
        } else {
            area(&[&own, &other])
        };
        let need = COOLING * watts / BOARD_RISE_C;
        // Temperature step through the board, 1.6 mm of via plating at 390 W/(m K).
        let conduct: f64 = near_vias
            .iter()
            .map(|&i| {
                let area = std::f64::consts::PI * (vias[i].drill + PLATING_MM) * PLATING_MM;
                390. * area * 1e-6 / 1.6e-3
            })
            .sum();
        let vias_short = same < need && !through && conduct > 0. && watts / conduct > VIA_STEP_C;
        let reachable = std::f64::consts::PI * SPREAD_MM * SPREAD_MM / 100.;
        let net_names: BTreeSet<_> = pads.iter().map(|p| p.net).collect();
        if total < need {
            let advice = if need > reachable {
                "Copper alone cannot cool this. Spread the heat over more parts or add a heatsink."
            } else {
                "Add or enlarge a pour on a net of this part, and link it to other layers with vias."
            };
            findings.push(json!({
                "kind":"hot_part","reference":r,"xy_nm":nm(center),"power_w":watts,
                "copper_cm2":round(total, 1),"needed_cm2":round(need, 1),"vias":near_vias.len(),"nets":net_names,
                "message":format!("{r} turns {watts} W into heat with about {total:.1} cm² of connected copper nearby. About {need:.1} cm² keeps the board under {BOARD_RISE_C} °C of warming. {advice}")
            }));
        } else if vias_short {
            let each = conduct / near_vias.len() as f64;
            let count = (watts / VIA_STEP_C / each).ceil() as usize;
            findings.push(json!({
                "kind":"thermal_vias","reference":r,"xy_nm":nm(center),"power_w":watts,
                "vias":near_vias.len(),"needed":count,"nets":net_names,
                "message":format!("{r} turns {watts} W into heat and reaches its main copper through only {} via(s). Use about {count} of this size close to its pads.", near_vias.len())
            }));
        }
        parts.push(json!({
            "reference":r,"power_w":watts,"copper_cm2":round(total, 1),"needed_cm2":round(need, 1),
            "same_side_cm2":round(same, 1),"vias":near_vias.len(),
            "status":if total < need || vias_short {"hot"} else {"ok"}
        }));
    }
    power_nets.retain(|n| !loads.currents_a.contains_key(*n));
    let all_nets = b.net_names();
    let unmatched: Vec<_> = loads
        .currents_a
        .keys()
        .filter(|n| !all_nets.contains(&n.as_str()))
        .chain(loads.power_w.keys().filter(|r| {
            !b.all("footprint")
                .any(|f| property(f, "Reference") == r.as_str())
        }))
        .collect();
    Ok(json!({
        "findings":findings,"nets":nets,"parts":parts,
        "unknown":{"currents":power_nets,"power":hot_unknown,"rated_only":ratings,"no_longer_on_board":unmatched},
        "assumptions":format!("Estimates only, not a thermal simulation. IPC-2221 with {rise} °C track warming, {COPPER_MM} mm copper unless the stackup says otherwise and {PLATING_MM} mm via plating. Every track of a net is assumed to carry the net's full current. Heat: still air, both board faces exposed, copper pours within {SPREAD_MM} mm of the part, {BOARD_RISE_C} °C board warming.")
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn loads(amps: f64, watts: f64) -> Loads {
        Loads {
            currents_a: [("/VCC".to_owned(), amps)].into(),
            power_w: [("U1".to_owned(), watts)].into(),
            ..Default::default()
        }
    }
    fn kinds(v: &Value) -> Vec<&str> {
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["kind"].as_str().unwrap())
            .collect()
    }
    fn pour(net: &str, layer: &str, half: f64) -> String {
        let (a, b) = (50. - half, 50. + half);
        format!(
            r#"(zone(net "{net}")(filled_polygon(layer "{layer}")(pts(xy {a} {a})(xy {b} {a})(xy {b} {b})(xy {a} {b}))))"#
        )
    }
    const PART: &str = r#"(footprint "IC" (layer "F.Cu")(at 50 50)(property "Reference" "U1")(property "Power" "2W")(pad "1" smd rect(at 0 0)(size 1 1)(net "/VCC"))(pad "2" smd rect(at 2 0)(size 1 1)(net "/GND")))"#;

    #[test]
    fn widths_match_published_ipc_2221_values() {
        // 1 A, 10 C, 1 oz: about 0.30 mm outside and 0.78 mm inside.
        assert!((needed_width(1., 10., 0.035, OUTER) - 0.30).abs() < 0.01);
        assert!((needed_width(1., 10., 0.035, INNER) - 0.78).abs() < 0.02);
        // The inverse returns the same current.
        let w = needed_width(3., 20., 0.07, OUTER);
        assert!((capacity(w * 0.07, 20., OUTER) - 3.).abs() < 1e-9);
    }
    #[test]
    fn flags_narrow_tracks_unless_a_pour_covers_them() -> Result<()> {
        let track =
            r#"(segment(start 45 50)(end 55 50)(width 0.25)(layer "F.Cu")(net "/VCC")(uuid "t1"))"#;
        let board = format!("(kicad_pcb (version 20260206) {PART}{track})");
        let v = load_review(&board, &loads(2., 0.))?;
        assert_eq!(kinds(&v), ["narrow_track"]);
        let f = &v["findings"][0];
        assert_eq!(f["xy_nm"], json!([50_000_000, 50_000_000]));
        let width = f["fix"]["copper"]["tracks"][0]["width_nm"]
            .as_i64()
            .unwrap();
        // The suggested width clears the finding.
        let fixed = board.replace("(width 0.25)", &format!("(width {})", width as f64 / 1e6));
        assert!(kinds(&load_review(&fixed, &loads(2., 0.))?).is_empty());
        let covered = board.replace(track, &format!("{track}{}", pour("/VCC", "F.Cu", 8.)));
        assert!(kinds(&load_review(&covered, &loads(2., 0.))?).is_empty());
        // Another net, another layer or a partial pour does not count.
        for other in [
            pour("/GND", "F.Cu", 8.),
            pour("/VCC", "B.Cu", 8.),
            pour("/VCC", "F.Cu", 2.),
        ] {
            let b = board.replace(track, &format!("{track}{other}"));
            assert_eq!(kinds(&load_review(&b, &loads(2., 0.))?), ["narrow_track"]);
        }
        Ok(())
    }
    #[test]
    fn counts_vias_per_layer_change() -> Result<()> {
        let via = |x: f64| format!(r#"(via(at {x} 50)(size 0.6)(drill 0.3)(net "/VCC"))"#);
        let board = |vias: String| format!("(kicad_pcb (version 20260206) {PART}{vias})");
        let v = load_review(&board(via(40.)), &loads(2., 0.))?;
        assert_eq!(kinds(&v), ["few_vias"]);
        let need = v["findings"][0]["needed"].as_u64().unwrap();
        let row = (0..need).map(|i| via(40. + i as f64)).collect::<String>();
        assert!(kinds(&load_review(&board(row), &loads(2., 0.))?).is_empty());
        // Two distant single vias are two weak layer changes.
        let v = load_review(&board(via(40.) + &via(70.)), &loads(2., 0.))?;
        assert_eq!(kinds(&v), ["few_vias", "few_vias"]);
        Ok(())
    }
    #[test]
    fn heat_needs_connected_copper_and_enough_vias() -> Result<()> {
        let board = |s: String| format!("(kicad_pcb (version 20260206) {PART}{s})");
        let check = |s: String, w: f64| -> Result<Value> { load_review(&board(s), &loads(0., w)) };
        assert_eq!(kinds(&check(String::new(), 1.)?), ["hot_part"]);
        assert!(kinds(&check(String::new(), 0.1)?).is_empty());
        let v = check(pour("/GND", "F.Cu", 20.), 1.)?;
        assert!(kinds(&v).is_empty(), "{v}");
        // A square of 40 mm is 16 cm2.
        let cm2 = v["parts"][0]["copper_cm2"].as_f64().unwrap();
        assert!((cm2 - 16.).abs() < 0.6, "{cm2}");
        // Copper on the far side needs a path to it.
        let back = pour("/GND", "B.Cu", 20.);
        assert_eq!(kinds(&check(back.clone(), 1.)?), ["hot_part"]);
        let via = |i: usize| {
            format!(
                r#"(via(at {} {})(size 0.6)(drill 0.3)(net "/GND"))"#,
                52 + i % 4,
                49 + i / 4
            )
        };
        let v = check(back.clone() + &via(0), 1.)?;
        assert_eq!(kinds(&v), ["thermal_vias"]);
        let need = v["findings"][0]["needed"].as_u64().unwrap() as usize;
        assert!(need <= 16, "{need}");
        let many = (0..need).map(via).collect::<String>();
        assert!(kinds(&check(back + &many, 1.)?).is_empty());
        assert!(kinds(&check(pour("/GND", "F.Cu", 25.), 3.)?).contains(&"over_rating"));
        Ok(())
    }
    #[test]
    fn widths_are_suggested_before_and_questioned_after_routing() -> Result<()> {
        let board = format!("(kicad_pcb (version 20260206) {PART})");
        let v = track_widths(&board, &loads(3., 0.))?;
        assert_eq!(v["missing_currents"], json!(["/GND"]));
        let vcc = v["nets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["net"] == "/VCC")
            .unwrap();
        let width = vcc["outer_width_nm"].as_i64().unwrap();
        assert!((1_350_000..1_450_000).contains(&width), "{vcc}");
        let routed = |w: f64, extra: &str| {
            format!(
                r#"(kicad_pcb (version 20260206) {PART}(segment(start 45 50)(end 40 50)(width {w})(layer "F.Cu")(net "/VCC")(uuid "t")){extra})"#
            )
        };
        assert!(wide_tracks(&routed(1.4, ""), &loads(3., 0.))?.is_empty());
        let v = wide_tracks(&routed(3., ""), &loads(0.5, 0.))?;
        assert_eq!(v[0]["kind"], "wide_track");
        // Without a stated current a wide track asks for one. A normal one does not.
        assert_eq!(wide_tracks(&routed(3., ""), &Loads::default())?.len(), 1);
        assert!(wide_tracks(&routed(0.5, ""), &Loads::default())?.is_empty());
        let at_pad = routed(1.6, "").replace("start 45 50", "start 50 50");
        let v = wide_tracks(&at_pad, &loads(3., 0.))?;
        assert!(
            v[0]["message"]
                .as_str()
                .unwrap()
                .contains("U1.1 is only 1 mm"),
            "{v:?}"
        );
        Ok(())
    }
    #[test]
    fn unknown_loads_are_listed_and_never_assumed() -> Result<()> {
        let board = format!("(kicad_pcb (version 20260206) {PART})");
        let v = load_review(&board, &Loads::default())?;
        assert!(kinds(&v).is_empty());
        assert_eq!(v["unknown"]["currents"], json!(["/GND", "/VCC"]));
        assert_eq!(v["unknown"]["power"], json!(["U1"]));
        let mut l = Loads::default();
        let short = Loads {
            currents_a: [("VCC".to_owned(), 1.)].into(),
            ..Loads::default()
        };
        l.merge(&board, &short)?;
        assert_eq!(l.currents_a.keys().collect::<Vec<_>>(), ["/VCC"]);
        for bad in [
            r#"{"currents_a":{"VDD":1}}"#,
            r#"{"currents_a":{"VCC":-1}}"#,
            r#"{"power_w":{"U9":1}}"#,
        ] {
            assert!(l.merge(&board, &serde_json::from_str(bad)?).is_err());
        }
        Ok(())
    }
}
