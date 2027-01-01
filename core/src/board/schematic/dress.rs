//! Net names drawn the way people draw them: a power symbol for a supply, a flag
//! for a signal, and one wire along neighbouring pins of the same net.
use super::*;
use crate::board::wiring::P;
use std::collections::BTreeMap;

const STUB: i64 = 2_540_000;

/// The value, the reference prefix and whether it stands up, of a power symbol.
pub(super) fn power(id: &str, src: &str) -> Result<(String, String, bool)> {
    let node = root(src)?;
    let def = definition(&node);
    ensure!(def["power"] == true, "{id} is not a power symbol");
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let up: f64 = list(&def["art"])
        .iter()
        .flat_map(|g| list(&g["points"]))
        .filter_map(|p| p[1].as_f64())
        .sum();
    Ok((
        def["value"].as_str().unwrap_or_default().to_owned(),
        def["prefix"].as_str().unwrap_or("#PWR").to_owned(),
        up >= 0.,
    ))
}
fn direction(angle: u16) -> P {
    match angle {
        180 => [-1, 0],
        90 => [0, -1],
        270 => [0, 1],
        _ => [1, 0],
    }
}
/// The quarter turn that points a power symbol away from its pin.
fn turned(up: bool, dir: P) -> u16 {
    let angle = match dir {
        [0, -1] => 0,
        [-1, 0] => 90,
        [0, 1] => 180,
        _ => 270,
    };
    (angle + if up { 0 } else { 180 }) % 360
}
struct Pin {
    at: P,
    angle: u16,
    text: String,
    owner: usize,
    /// The symbol has two pins, like a resistor.
    simple: bool,
}

/// Turn the pin labels of `plan` into flags, power symbols and short wires. All of
/// them are global, so a flag and a power symbol of one name are one net.
pub(super) fn dress(
    sheet: &Value,
    plan: &mut SheetEdit,
    groups: &[Group],
    external: &BTreeMap<String, String>,
) -> Result<()> {
    let empty = vec![];
    let symbols = sheet["symbols"].as_array().unwrap_or(&empty);
    let mut pins: BTreeMap<P, (usize, usize)> = BTreeMap::new();
    for (i, s) in symbols.iter().enumerate() {
        let own = s["pins"].as_array().unwrap_or(&empty);
        for k in own {
            pins.insert(serde_json::from_value(k["xy_nm"].clone())?, (i, own.len()));
        }
    }
    let block = |i: usize| {
        let name = symbols[i]["ref"].as_str().unwrap_or_default();
        groups
            .iter()
            .position(|g| g.parts.iter().any(|p| p == name))
    };
    let (labels, other): (Vec<_>, Vec<_>) = std::mem::take(&mut plan.labels_at)
        .into_iter()
        .partition(|(at, ..)| pins.contains_key(at));
    // Labels on wires keep their place and become flags too.
    plan.flags_at.extend(other);
    let mut open: Vec<Pin> = labels
        .into_iter()
        .map(|(at, angle, text)| {
            let (owner, count) = pins[&at];
            Pin {
                at,
                angle,
                text,
                owner,
                simple: count <= 2,
            }
        })
        .collect();
    // Along the edge of a symbol, or along a row of parts.
    open.sort_by_key(|p| {
        let along = usize::from(direction(p.angle)[0] != 0);
        (p.angle, p.at[1 - along], p.at[along])
    });
    // Pins that lie on one spot, as on a USB-C socket, need one name.
    open.dedup_by(|a, b| a.at == b.at && a.text == b.text);
    let mut segments: Vec<[P; 2]> = plan.wires.clone();
    segments.extend(
        sheet["wires"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| {
                let p: Vec<[f64; 2]> = serde_json::from_value(w["points"].clone()).ok()?;
                let nm = |p: [f64; 2]| p.map(|v| (v * 1e6).round() as i64);
                (p.len() == 2).then(|| [nm(p[0]), nm(p[1])])
            }),
    );
    let mut taken: HashSet<P> = open.iter().map(|p| p.at).collect();
    taken.extend(pins.keys());
    let mut used: HashSet<String> = symbols
        .iter()
        .filter_map(|s| s["ref"].as_str().map(str::to_owned))
        .chain(plan.symbols.iter().map(|s| s.reference.clone()))
        .collect();
    let origin = |i: usize| -> P {
        [0, 1].map(|k| (symbols[i]["xy"][k].as_f64().unwrap_or(0.) * 1e6).round() as i64)
    };
    // Nothing stands between two parts of a row that share a wire.
    let beside = |a: usize, b: usize| {
        let (a, b) = (origin(a), origin(b));
        !(0..symbols.len())
            .map(origin)
            .any(|p| a[0] < p[0] && p[0] < b[0] && (p[1] - a[1]).abs() < 6 * STUB)
    };
    let follows = |a: &Pin, b: &Pin| {
        let along = usize::from(direction(a.angle)[0] != 0);
        let far = b.at[along] - a.at[along];
        a.angle == b.angle
            && a.text == b.text
            && a.at[1 - along] == b.at[1 - along]
            && if a.owner == b.owner {
                far == STUB
            } else {
                a.simple
                    && b.simple
                    && along == 0
                    && (3 * STUB..=10 * STUB).contains(&far)
                    && block(a.owner).is_some()
                    && block(a.owner) == block(b.owner)
                    && origin(a.owner)[1] == origin(b.owner)[1]
                    && beside(a.owner, b.owner)
            }
    };
    let mut runs: Vec<Vec<&Pin>> = vec![];
    for p in &open {
        match runs.last_mut().filter(|r| follows(r[r.len() - 1], p)) {
            Some(run) => run.push(p),
            None => runs.push(vec![p]),
        }
    }
    let hits = |s: [P; 2], own: &[P], segments: &[[P; 2]], taken: &HashSet<P>| {
        taken
            .iter()
            .any(|p| !own.contains(p) && (s.contains(p) || interior(s[0], s[1], *p)))
            || segments.iter().any(|w| {
                w.iter().any(|p| s.contains(p) || interior(s[0], s[1], *p))
                    || s.iter().any(|p| interior(w[0], w[1], *p))
            })
    };
    for run in runs {
        let dir = direction(run[0].angle);
        let own: Vec<P> = run.iter().map(|p| p.at).collect();
        let feet: Vec<P> = own
            .iter()
            .map(|p| [0, 1].map(|i| p[i] + STUB * dir[i]))
            .collect();
        let mut wires: Vec<[P; 2]> = vec![];
        if run.len() > 1 || !run[0].simple || dir[0] != 0 {
            wires.extend(own.iter().zip(&feet).map(|(a, b)| [*a, *b]));
            wires.extend(feet.windows(2).map(|w| [w[0], w[1]]));
        }
        if wires.iter().any(|w| hits(*w, &own, &segments, &taken)) {
            // No room for wires: a flag on each pin.
            plan.flags_at
                .extend(run.iter().map(|p| (p.at, p.angle, p.text.clone())));
            continue;
        }
        let end = if wires.is_empty() { own[0] } else { feet[0] };
        if !wires.is_empty() {
            taken.extend(&feet);
            if run.len() > 2 {
                plan.junctions.extend(&feet[1..feet.len() - 1]);
            }
        }
        segments.extend(&wires);
        plan.wires.extend(wires);
        // The name of a supply above or below a pin is wider than the pins are apart.
        let narrow = dir[0] == 0
            && open.iter().any(|p| {
                p.owner == run[0].owner
                    && p.angle == run[0].angle
                    && p.text != run[0].text
                    && (p.at[0] - own[0][0]).abs() < 3 * STUB
            });
        let id = format!("power:{}", run[0].text);
        match external.get(&id).filter(|_| !narrow) {
            Some(src) => {
                let (value, prefix, up) = power(&id, src)?;
                let reference = (1u32..)
                    .map(|k| format!("{prefix}{k}"))
                    .find(|r| used.insert(r.clone()))
                    .unwrap_or_default();
                plan.symbols.push(SymbolEdit {
                    any_package: false,
                    id: None,
                    lib: id,
                    reference,
                    symbol_unit: None,
                    footprint: None,
                    alternates: Default::default(),
                    value: Some(value),
                    value_si: None,
                    unit: None,
                    properties: Default::default(),
                    xy: end,
                    angle: turned(up, dir),
                });
            }
            None => plan.flags_at.push((end, run[0].angle, run[0].text.clone())),
        }
    }
    Ok(())
}
