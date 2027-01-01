//! One wire with one power symbol or label for a row of pins, instead of a
//! symbol on every pin.
use super::*;
use crate::board::wiring::P;
use std::collections::BTreeMap;

const GRID: i64 = 1_270_000;
/// Pins further apart than this get a rail of their own.
const FAR: i64 = 50_800_000;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rail {
    /// Pins such as U1.11, or every pin of that name such as U1.VDD.
    pub pins: Vec<String>,
    /// Library id of the power symbol, such as power:+3V3 or power:GND.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<String>,
    /// A net label in place of a power symbol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}
#[derive(Default)]
pub(super) struct Drawn {
    pub symbols: Vec<SymbolEdit>,
    pub paths: Vec<Vec<P>>,
    pub labels: Vec<([i64; 2], u16, String)>,
}
/// The label angle that reads away from a pin.
pub(super) fn reading(dir: P) -> u16 {
    match dir {
        [-1, 0] => 180,
        [0, -1] => 90,
        [0, 1] => 270,
        _ => 0,
    }
}
/// Direction from the body of a symbol out of one of its pins.
pub(super) fn outward(sheet: &Value, symbol: &Value, number: &str) -> Option<P> {
    let toward = sheet["defs"]
        .as_array()?
        .iter()
        .find(|d| d["lib"] == symbol["lib"])?["pins"]
        .as_array()?
        .iter()
        .find(|p| p["number"] == number)?["angle"]
        .as_f64()?
        .to_radians();
    let origin = json!({"angle":symbol["angle"],"mirror":symbol["mirror"]});
    let [dx, dy] = pin_xy(&origin, [-toward.cos(), -toward.sin()]);
    Some(if dx.abs() >= dy.abs() {
        [if dx < 0. { -1 } else { 1 }, 0]
    } else {
        [0, if dy < 0. { -1 } else { 1 }]
    })
}
fn find(sheet: &Value, name: &str) -> Result<Vec<(P, P)>> {
    let (part, pin) = name.rsplit_once('.').with_context(|| {
        format!("rail pin {name} must be REFERENCE.PIN, such as U1.11 or U1.VDD")
    })?;
    let mut by_number = vec![];
    let mut by_name = vec![];
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    for s in list(&sheet["symbols"]).iter().filter(|s| s["ref"] == part) {
        for k in list(&s["pins"]) {
            let to = if k["number"] == pin {
                &mut by_number
            } else if k["name"] == pin {
                &mut by_name
            } else {
                continue;
            };
            let at: P = serde_json::from_value(k["xy_nm"].clone())?;
            let number = k["number"].as_str().unwrap_or_default();
            to.push((at, outward(sheet, s, number).context("pin direction")?));
        }
    }
    let found = if by_number.is_empty() {
        by_name
    } else {
        by_number
    };
    ensure!(!found.is_empty(), "unknown pin {name} for a rail");
    Ok(found)
}
type Box2 = [P; 2];
/// Whether a horizontal or vertical wire runs through a box.
fn through([a, b]: [P; 2], [lo, hi]: Box2) -> bool {
    (0..2).all(|i| a[i].min(b[i]) < hi[i] && a[i].max(b[i]) > lo[i])
}
/// Two wires on one line that share more than a point.
fn along(a: [P; 2], b: [P; 2]) -> bool {
    (0..2).any(|i| {
        let j = 1 - i;
        a[0][i] == a[1][i]
            && b[0][i] == b[1][i]
            && a[0][i] == b[0][i]
            && a[0][j].min(a[1][j]) < b[0][j].max(b[1][j])
            && b[0][j].min(b[1][j]) < a[0][j].max(a[1][j])
    })
}

pub(super) fn draw(
    sheet: &Value,
    rails: &[Rail],
    external: &BTreeMap<String, String>,
) -> Result<Drawn> {
    let mut out = Drawn::default();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mm = |v: f64| (v * 1e6).round() as i64;
    let mut boxes: Vec<Box2> = list(&sheet["symbols"])
        .iter()
        .filter_map(|s| {
            let def = list(&sheet["defs"])
                .into_iter()
                .find(|d| d["lib"] == s["lib"])?;
            let e = extent(&def, s, s["unit"].as_f64().unwrap_or(1.) as u64)?;
            // Wires may touch the ends of the pins, not run between them.
            Some([e.all[0].map(|v| mm(v) + 1), e.all[1].map(|v| mm(v) - 1)])
        })
        .collect();
    let mut wires: Vec<[P; 2]> = list(&sheet["wires"])
        .iter()
        .filter_map(|w| {
            let p: Vec<[f64; 2]> = serde_json::from_value(w["points"].clone()).ok()?;
            (p.len() == 2).then(|| [p[0].map(mm), p[1].map(mm)])
        })
        .collect();
    let pins: Vec<P> = list(&sheet["symbols"])
        .iter()
        .flat_map(|s| list(&s["pins"]))
        .filter_map(|k| serde_json::from_value(k["xy_nm"].clone()).ok())
        .collect();
    let mut used: HashSet<String> = list(&sheet["symbols"])
        .iter()
        .filter_map(|s| s["ref"].as_str().map(str::to_owned))
        .collect();

    for rail in rails {
        ensure!(
            rail.power.is_some() != rail.label.is_some() && !rail.pins.is_empty(),
            "a rail needs pins and either power or label, such as {{\"pins\":[\"U1.VDD\"],\"power\":\"power:+3V3\"}}"
        );
        // The power symbol: its text, and whether it stands up or hangs down.
        let symbol = match &rail.power {
            None => None,
            Some(id) => {
                let src = external
                    .get(id)
                    .with_context(|| format!("unknown power symbol {id}, such as power:+3V3"))?;
                let (value, prefix, up) = dress::power(id, src)?;
                Some((id, value, prefix, up))
            }
        };
        let mut groups: BTreeMap<P, Vec<P>> = BTreeMap::new();
        for name in &rail.pins {
            for (at, dir) in find(sheet, name)? {
                let row = groups.entry(dir).or_default();
                if !row.contains(&at) {
                    row.push(at);
                }
            }
        }
        let mut rows: Vec<(P, Vec<P>)> = vec![];
        for (dir, mut row) in groups {
            let side = usize::from(dir[0] != 0); // The axis the rail runs along.
            row.sort_by_key(|p| (p[side], p[1 - side]));
            let mut part = vec![row[0]];
            for p in &row[1..] {
                if p[side] - part.last().unwrap()[side] > FAR {
                    rows.push((dir, std::mem::take(&mut part)));
                }
                part.push(*p);
            }
            rows.push((dir, part));
        }
        for (dir, row) in rows {
            let side = usize::from(dir[0] != 0);
            let axis = 1 - side;
            let sign = dir[axis];
            let far = row.iter().map(|p| p[axis] * sign).max().unwrap();
            let stands: P = match &symbol {
                Some((_, _, _, true)) => [0, -1],
                Some(_) => [0, 1],
                None => dir,
            };
            // The distance between pins and rail: the first with free room.
            let plan = [4, 6, 8, 10, 12, 2, 16].into_iter().find_map(|steps| {
                let line = (far + steps * GRID) * sign;
                let foot = |p: P| {
                    let mut q = p;
                    q[axis] = line;
                    q
                };
                let mut paths: Vec<Vec<P>> = row.iter().map(|p| vec![*p, foot(*p)]).collect();
                let (mut first, mut last) = (foot(row[0]), foot(row[row.len() - 1]));
                let end;
                if stands == dir {
                    // Out of the middle of the rail, away from the pins.
                    let from = foot(row[row.len() / 2]);
                    end = [0, 1].map(|i| from[i] + 2 * GRID * dir[i]);
                    paths.push(vec![from, end]);
                } else if stands[side] != 0 {
                    // Along the rail, past its last pin.
                    let tip = if stands[side] < 0 {
                        &mut first
                    } else {
                        &mut last
                    };
                    tip[side] += 2 * GRID * stands[side];
                    end = *tip;
                } else {
                    // The symbol would point back at the pins: put it beside them.
                    last[side] += 4 * GRID;
                    end = last;
                }
                if first != last {
                    paths.push(vec![first, last]);
                }
                let segments: Vec<[P; 2]> = paths.iter().map(|p| [p[0], p[1]]).collect();
                let blocked = segments.iter().any(|s| {
                    boxes.iter().any(|b| through(*s, *b))
                        || wires.iter().any(|w| along(*s, *w))
                        || pins.iter().any(|p| interior(s[0], s[1], *p))
                });
                // Room for the power symbol and its text.
                let room = {
                    let mut lo = [end[0] - 2 * GRID, end[1]];
                    let mut hi = [end[0] + 2 * GRID, end[1]];
                    if stands[1] < 0 {
                        lo[1] -= 4 * GRID
                    } else {
                        hi[1] += 4 * GRID
                    }
                    [lo, hi]
                };
                let crowded = symbol.is_some()
                    && (boxes
                        .iter()
                        .any(|b| (0..2).all(|i| b[0][i] < room[1][i] && room[0][i] < b[1][i]))
                        || wires.iter().any(|w| through(*w, room)));
                (!blocked && !crowded).then_some((paths, segments, end, room))
            });
            let Some((paths, segments, end, room)) = plan else {
                anyhow::bail!(
                    "no free room for a rail along {}. Leave about 15 mm free beside these pins, or draw it with paths",
                    rail.pins.join(", ")
                );
            };
            wires.extend(segments);
            out.paths.extend(paths);
            match (&symbol, &rail.label) {
                (Some((id, value, prefix, _)), _) => {
                    let reference = (1u32..)
                        .map(|k| format!("{prefix}{k}"))
                        .find(|r| used.insert(r.clone()))
                        .unwrap_or_default();
                    boxes.push(room);
                    out.symbols.push(SymbolEdit {
                        any_package: false,
                        id: None,
                        lib: id.to_string(),
                        reference,
                        symbol_unit: None,
                        footprint: None,
                        alternates: Default::default(),
                        value: Some(value.clone()),
                        value_si: None,
                        unit: None,
                        properties: Default::default(),
                        xy: end,
                        angle: 0,
                    });
                }
                (None, Some(text)) => out.labels.push((end, reading(dir), label_text(text)?)),
                (None, None) => unreachable!(),
            }
        }
    }
    Ok(out)
}

/// Rows of separate power symbols with one value that a single rail replaces, and
/// the edit that does it.
pub fn repeated_power(s: &str) -> Result<Vec<Value>> {
    const NEAR: i64 = 13_000_000;
    let sheet = scene(s)?;
    let empty = vec![];
    let list = |v: &'static str| sheet[v].as_array().unwrap_or(&empty);
    let nm = |v: &Value| [0, 1].map(|i| (v[i].as_f64().unwrap_or(0.) * 1e6).round() as i64);
    let wires: Vec<(&str, [P; 2])> = list("wires")
        .iter()
        .filter(|w| w["kind"] == "wire" && w["points"].as_array().is_some_and(|p| p.len() == 2))
        .map(|w| {
            let p = &w["points"];
            (w["id"].as_str().unwrap_or_default(), [nm(&p[0]), nm(&p[1])])
        })
        .collect();
    let joined: HashSet<P> = list("annotations")
        .iter()
        .filter(|a| a["kind"] != "text")
        .map(|a| nm(&a["xy"]))
        .collect();
    let is_power = |s: &Value| s["ref"].as_str().is_some_and(|r| r.starts_with("#PWR"));
    struct Item<'a> {
        id: &'a str,
        at: P,
        dir: P,
        pin: String,
        wires: Vec<&'a str>,
    }
    let mut rows: BTreeMap<(&str, P), Vec<Item>> = BTreeMap::new();
    for p in list("symbols").iter().filter(|s| is_power(s)) {
        // Follow plain wires from the symbol to the one pin it feeds.
        let (mut at, mut path) = (nm(&p["xy"]), vec![]);
        let found = loop {
            let here = list("symbols")
                .iter()
                .filter(|s| !is_power(s))
                .find_map(|s| {
                    let k = s["pins"]
                        .as_array()?
                        .iter()
                        .find(|k| k["xy_nm"] == json!(at))?;
                    let number = k["number"].as_str()?;
                    Some((
                        format!("{}.{number}", s["ref"].as_str()?),
                        outward(&sheet, s, number)?,
                    ))
                });
            let next: Vec<_> = wires
                .iter()
                .filter(|(id, w)| w.contains(&at) && !path.contains(id))
                .collect();
            if joined.contains(&at) || next.len() > 1 || (here.is_some() && !next.is_empty()) {
                break None;
            }
            if here.is_some() {
                break here;
            }
            let Some((id, w)) = next.first() else {
                break None;
            };
            path.push(*id);
            at = if w[0] == at { w[1] } else { w[0] };
        };
        if let Some((pin, dir)) = found {
            rows.entry((p["lib"].as_str().unwrap_or_default(), dir))
                .or_default()
                .push(Item {
                    id: p["id"].as_str().unwrap_or_default(),
                    at,
                    dir,
                    pin,
                    wires: path,
                });
        }
    }
    let mut out = vec![];
    for ((lib, _), mut items) in rows {
        let side = usize::from(items[0].dir[0] != 0);
        items.sort_by_key(|i| (i.at[1 - side], i.at[side]));
        let mut runs: Vec<Vec<&Item>> = vec![];
        for i in &items {
            match runs.last_mut().filter(|r| {
                let last = r[r.len() - 1].at;
                last[1 - side] == i.at[1 - side] && i.at[side] - last[side] <= NEAR
            }) {
                Some(run) => run.push(i),
                None => runs.push(vec![i]),
            }
        }
        for run in runs.iter().filter(|r| r.len() > 2) {
            let pins: Vec<&str> = run.iter().map(|i| i.pin.as_str()).collect();
            let remove: Vec<&str> = run
                .iter()
                .flat_map(|i| [i.id].into_iter().chain(i.wires.iter().copied()))
                .collect();
            out.push(json!({
                "kind":"repeated_power","power":lib,"pins":pins,
                "fix":{"remove":remove,"rails":[{"pins":pins,"power":lib}]},
                "message":format!("{} separate {lib} symbols stand side by side at {}. Use one rail with one symbol", run.len(), pins.join(", "))
            }));
        }
    }
    Ok(out)
}
