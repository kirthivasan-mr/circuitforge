//! Schematic wire planning shared by MCP, chat and the workspace.
//!
//! KiCad joins a wire end to another wire only at that wire's ends or at a
//! junction. The planner splits a segment wherever a new end lands on its
//! interior and adds a junction where three or more wire ends meet at a new
//! end. Crossings stay apart, so two wires that only cross are never joined.

use super::schematic::interior;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub type P = [i64; 2];

/// One pin of a placed symbol, as `R1.2` or `D1.A` (number or pin name).
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub from: String,
    pub to: String,
    /// Optional bend points between the pins. Without them the wire runs
    /// horizontally from `from`, then vertically into `to`.
    #[serde(default)]
    pub via: Vec<P>,
}

#[derive(Default, Debug, PartialEq, Serialize)]
pub struct Plan {
    /// New two-point segments to write.
    pub add: Vec<[P; 2]>,
    /// UUIDs of existing wires replaced by their split halves.
    pub remove: Vec<String>,
    /// Junctions to add.
    pub junctions: Vec<P>,
}

/// Plan new polyline `paths` against the `existing` two-point wires
/// (UUID, ends) and the junctions already on the sheet. `pins` are the
/// sheet's pin connection points (label such as R1.2, position): a new wire
/// may end on a pin but never pass over one, because KiCad would not join it
/// there and the drawing would look connected.
pub fn plan(
    existing: &[(String, [P; 2])],
    have: &HashSet<P>,
    paths: &[Vec<P>],
    pins: &[(String, P)],
) -> Result<Plan> {
    // (origin UUID for unsplit saved wires, ends)
    let mut wires: Vec<(Option<String>, [P; 2])> = existing
        .iter()
        .map(|(id, w)| (Some(id.clone()), *w))
        .collect();
    let mut fresh = vec![false; wires.len()];
    for path in paths {
        ensure!(path.len() >= 2, "a wire path needs two or more points");
        for s in path.windows(2) {
            if s[0] != s[1] {
                wires.push((None, [s[0], s[1]]));
                fresh.push(true);
            }
        }
    }
    ensure!(fresh.iter().any(|&f| f), "wire paths have no length");
    for ((_, w), _) in wires.iter().zip(&fresh).filter(|(_, f)| **f) {
        if let Some((name, _)) = pins.iter().find(|(_, p)| interior(w[0], w[1], *p)) {
            anyhow::bail!(
                "wire passes over pin {name}; end it on the pin or add via points around it"
            );
        }
    }
    for (i, (_, w)) in wires.iter().enumerate() {
        for (j, (_, o)) in wires.iter().enumerate().skip(i + 1) {
            ensure!(
                !(fresh[i] || fresh[j]) || !overlap(*w, *o),
                "wires overlap along their length"
            );
        }
    }
    let mut remove = vec![];
    for _ in 0..4096 {
        let mut split = None;
        'find: for (i, (_, w)) in wires.iter().enumerate() {
            for (j, (_, o)) in wires.iter().enumerate() {
                if i == j || !(fresh[i] || fresh[j]) {
                    continue;
                }
                if let Some(&p) = o.iter().find(|&&p| interior(w[0], w[1], p)) {
                    split = Some((i, p));
                    break 'find;
                }
            }
        }
        let Some((i, p)) = split else {
            let mut count: HashMap<P, usize> = HashMap::new();
            let mut ends = HashSet::new();
            for (k, (_, w)) in wires.iter().enumerate() {
                for &p in w {
                    *count.entry(p).or_default() += 1;
                    if fresh[k] {
                        ends.insert(p);
                    }
                }
            }
            let mut junctions: Vec<P> = ends
                .into_iter()
                .filter(|p| count[p] >= 3 && !have.contains(p))
                .filter(|&p| !wires.iter().any(|(_, w)| interior(w[0], w[1], p)))
                .collect();
            junctions.sort();
            let add = wires
                .iter()
                .zip(&fresh)
                .filter(|(_, f)| **f)
                .map(|((_, w), _)| *w)
                .collect();
            return Ok(Plan {
                add,
                remove,
                junctions,
            });
        };
        let (id, [a, b]) = wires.remove(i);
        fresh.remove(i);
        remove.extend(id);
        wires.extend([(None, [a, p]), (None, [p, b])]);
        fresh.extend([true, true]);
    }
    anyhow::bail!("wire split did not settle")
}

/// Two collinear segments that share more than one point.
fn overlap([a, b]: [P; 2], [c, d]: [P; 2]) -> bool {
    let line = |p: P| {
        (b[0] - a[0]) as i128 * (p[1] - a[1]) as i128
            == (b[1] - a[1]) as i128 * (p[0] - a[0]) as i128
    };
    line(c)
        && line(d)
        && ([a, b] == [c, d]
            || [a, b] == [d, c]
            || interior(a, b, c)
            || interior(a, b, d)
            || interior(c, d, a)
            || interior(c, d, b))
}

/// Resolve `links` to polylines using the absolute pins in a sheet scene.
pub fn paths(scene: &serde_json::Value, links: &[Link]) -> Result<Vec<Vec<P>>> {
    let pin = |name: &str| -> Result<P> {
        let (r, p) = name
            .rsplit_once('.')
            .context("pin must be REFERENCE.PIN, e.g. R1.2 or D1.A")?;
        let pins = || {
            scene["symbols"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| s["ref"] == r)
                .flat_map(|s| s["pins"].as_array().into_iter().flatten())
        };
        let at = |key: &str| -> Vec<P> {
            let set: HashSet<P> = pins()
                .filter(|k| k[key] == p)
                .filter_map(|k| serde_json::from_value(k["xy_nm"].clone()).ok())
                .collect();
            set.into_iter().collect()
        };
        // Pin numbers win; names are a fallback, e.g. D1.A or BT1.+.
        let mut found = at("number");
        if found.is_empty() {
            found = at("name");
        }
        match found.as_slice() {
            [one] => Ok(*one),
            [] => anyhow::bail!("unknown pin {name}"),
            _ => anyhow::bail!("ambiguous pin {name}"),
        }
    };
    links
        .iter()
        .map(|l| {
            let (a, b) = (pin(&l.from)?, pin(&l.to)?);
            ensure!(a != b, "{} and {} share a position", l.from, l.to);
            // Each leg runs horizontally, then vertically.
            let mut path = vec![a];
            for &next in l.via.iter().chain([&b]) {
                let last = *path.last().unwrap();
                if last[0] != next[0] && last[1] != next[1] {
                    path.push([next[0], last[1]]);
                }
                path.push(next);
            }
            path.dedup();
            Ok(path)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> HashSet<P> {
        HashSet::new()
    }

    #[test]
    fn tee_splits_and_joins() {
        let old = [("w".into(), [[0, 0], [10, 0]])];
        let p = plan(&old, &none(), &[vec![[5, 0], [5, 5]]], &[]).unwrap();
        assert_eq!(p.remove, ["w"]);
        assert_eq!(p.junctions, [[5, 0]]);
        assert_eq!(p.add.len(), 3);
    }

    #[test]
    fn crossing_stays_apart() {
        let old = [("w".into(), [[0, 0], [10, 0]])];
        let p = plan(&old, &none(), &[vec![[5, -5], [5, 5]]], &[]).unwrap();
        assert!(p.remove.is_empty() && p.junctions.is_empty());
        assert_eq!(p.add, [[[5, -5], [5, 5]]]);
    }

    #[test]
    fn new_wire_split_by_existing_end() {
        let old = [("w".into(), [[5, 0], [5, 5]])];
        let p = plan(&old, &none(), &[vec![[0, 0], [10, 0]]], &[]).unwrap();
        assert!(p.remove.is_empty());
        assert_eq!(p.junctions, [[5, 0]]);
        assert_eq!(p.add.len(), 2);
    }

    #[test]
    fn existing_junction_is_not_repeated() {
        let old = [
            ("a".into(), [[0, 0], [5, 0]]),
            ("b".into(), [[5, 0], [10, 0]]),
        ];
        let have = HashSet::from([[5, 0]]);
        let p = plan(&old, &have, &[vec![[5, 0], [5, 5]]], &[]).unwrap();
        assert!(p.junctions.is_empty() && p.remove.is_empty());
    }

    #[test]
    fn corner_and_zero_length() {
        let p = plan(&[], &none(), &[vec![[0, 0], [0, 0], [5, 0], [5, 5]]], &[]).unwrap();
        assert_eq!(p.add, [[[0, 0], [5, 0]], [[5, 0], [5, 5]]]);
        assert!(p.junctions.is_empty());
        assert!(plan(&[], &none(), &[vec![[1, 1], [1, 1]]], &[]).is_err());
    }

    #[test]
    fn pins_block_pass_through_but_not_ends() {
        let pins = [("U1.3".to_string(), [5, 0])];
        let e = plan(&[], &none(), &[vec![[0, 0], [10, 0]]], &pins).unwrap_err();
        assert!(e.to_string().contains("U1.3"));
        assert!(plan(&[], &none(), &[vec![[0, 0], [5, 0]]], &pins).is_ok());
        // A saved wire already over a pin does not block an unrelated edit.
        let old = [("w".into(), [[0, 0], [10, 0]])];
        assert!(plan(&old, &none(), &[vec![[20, 0], [20, 5]]], &pins).is_ok());
    }

    #[test]
    fn overlaps_are_refused() {
        let old = [("w".into(), [[0, 0], [10, 0]])];
        assert!(plan(&old, &none(), &[vec![[5, 0], [15, 0]]], &[]).is_err());
        assert!(plan(&old, &none(), &[vec![[10, 0], [0, 0]]], &[]).is_err());
        assert!(plan(&[], &none(), &[vec![[0, 0], [10, 0], [5, 0]]], &[]).is_err());
        // Touching end to end is fine.
        assert!(plan(&old, &none(), &[vec![[10, 0], [20, 0]]], &[]).is_ok());
    }

    #[test]
    fn links_resolve_pins() {
        let scene = serde_json::json!({"symbols":[
            {"ref":"R1","pins":[{"number":"1","name":"~","xy_nm":[0,0]},{"number":"2","name":"~","xy_nm":[0,10]}]},
            {"ref":"D1","pins":[{"number":"1","name":"K","xy_nm":[20,30]},{"number":"2","name":"A","xy_nm":[20,20]}]}
        ]});
        let l = |from: &str, to: &str| Link {
            from: from.into(),
            to: to.into(),
            via: vec![],
        };
        let p = paths(&scene, &[l("R1.2", "D1.A")]).unwrap();
        assert_eq!(p, [vec![[0, 10], [20, 10], [20, 20]]]);
        assert!(paths(&scene, &[l("R1.3", "D1.A")]).is_err());
        assert!(paths(&scene, &[l("R1", "D1.A")]).is_err());
    }
}
