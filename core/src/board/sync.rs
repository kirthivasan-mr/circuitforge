//! Merge a netlist-derived model into a linked board. Match only direct UUID
//! paths. Preserve the original board text outside the affected footprints.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

fn property<'a>(f: &Node<'a>, key: &str) -> Option<&'a str> {
    f.all("property")
        .find(|p| p.arg(1) == key)
        .map(|p| p.arg(2))
}
fn path<'a>(f: &Node<'a>) -> Result<&'a str> {
    ensure!(f.all("path").count() == 1, "ambiguous sheet link");
    let id = f
        .field("path")
        .strip_prefix('/')
        .context("missing sheet link")?;
    // The sheets above the symbol come first: /sheet/symbol.
    ensure!(
        id.split('/')
            .all(|id| id.len() == 36 && id.bytes().all(|c| c == b'-' || c.is_ascii_hexdigit())),
        "unsupported schematic link on a footprint"
    );
    Ok(id)
}
fn symbol(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
fn protected(board: &Node, f: &Node) -> bool {
    locked(f)
        || has_outline(f)
        || f.field("uuid").is_empty()
        || f.kids
            .iter()
            .any(|n| matches!(n.tag(), "zone" | "group") || locked(n))
        || board.all("group").any(|g| g.s.contains(f.field("uuid")))
}
/// Numbered pads keyed by (number, occurrence). A pin may own several pads, which
/// must share one net. Unnumbered mechanical or aperture pads carry no net and are skipped.
fn slots<'b, 'a>(f: &'b Node<'a>) -> Vec<((&'a str, usize), &'b Node<'a>)> {
    let mut seen = BTreeMap::<&str, usize>::new();
    f.all("pad")
        .filter(|p| !packages::unnumbered(p))
        .map(|p| {
            let k = seen.entry(p.arg(1)).or_default();
            *k += 1;
            ((p.arg(1), *k), p)
        })
        .collect()
}
fn pad_nets<'a>(f: &Node<'a>) -> Result<BTreeMap<(&'a str, usize), &'a str>> {
    let mut out = BTreeMap::new();
    let mut by_number = BTreeMap::new();
    for (slot, pad) in slots(f) {
        let net = pad
            .all("net")
            .next()
            .map_or("", |n| n.arg(n.kids.len() - 1));
        ensure!(
            *by_number.entry(slot.0).or_insert(net) == net,
            "pads {} on one pin carry different nets",
            slot.0
        );
        out.insert(slot, net);
    }
    Ok(out)
}
/// Pads whose pin has another electrical type now, with the place of the old one.
/// KiCad adds a mark such as +no_connect, which is not part of the type.
fn new_types<'a>(old: &Node, new: &Node<'a>) -> Vec<(Range<usize>, &'a str)> {
    let wanted = slots(new);
    slots(old)
        .into_iter()
        .filter_map(|(slot, pad)| {
            let now = pad.all("pintype").next()?;
            let kind = wanted.iter().find(|(s, _)| *s == slot)?.1.field("pintype");
            let same = now.arg(1).split('+').next() == kind.split('+').next();
            (!same && !kind.is_empty()).then(|| now.kids.get(1).map(|k| (k.r.clone(), kind)))?
        })
        .collect()
}
fn summary(f: &Node) -> Value {
    let properties = value::FIELDS
        .iter()
        .filter_map(|key| property(f, key).map(|v| (*key, v)))
        .collect::<BTreeMap<_, _>>();
    json!({"footprint":f.arg(1),"value":property(f,"Value"),"properties":properties})
}
fn pose(f: &Node) -> Result<([i64; 2], u8)> {
    let at = f.all("at").next().context("missing footprint position")?;
    let deg = at
        .kids
        .get(3)
        .map(|n| n.s.parse::<f64>())
        .transpose()?
        .unwrap_or(0.);
    ensure!(
        deg.is_finite() && deg % 90. == 0.,
        "sync requires quarter-turn rotations"
    );
    Ok((pos(at)?, (deg.rem_euclid(360.) / 90.) as u8))
}
pub fn synchronize(
    pcb: &str,
    generated: &str,
    remove: &BTreeSet<String>,
) -> Result<(String, Value)> {
    merge(pcb, generated, remove, &BTreeSet::new(), true)
}
/// `linked_only` refuses a board without any footprint that belongs to the schematic.
pub(super) fn merge(
    pcb: &str,
    generated: &str,
    remove: &BTreeSet<String>,
    refresh: &BTreeSet<String>,
    linked_only: bool,
) -> Result<(String, Value)> {
    let board = root(pcb)?;
    ensure!(
        board.tag() == "kicad_pcb" && matches!(board.field("version"), "20241229" | "20260206"),
        "sync requires a linked KiCad 9 or 10 board"
    );
    let mut old = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut refs = BTreeSet::new();
    for f in board.all("footprint") {
        ensure!(ids.insert(f.field("uuid")), "ambiguous PCB UUID");
        if let Some(reference) = property(f, "Reference") {
            ensure!(
                refs.insert(reference) || f.field("path").is_empty(),
                "ambiguous PCB reference"
            );
        }
        if !f.field("path").is_empty() {
            ensure!(
                old.insert(path(f)?, f).is_none(),
                "duplicate schematic path"
            )
        }
    }
    ensure!(
        !linked_only || !old.is_empty(),
        "no linked footprints on this board"
    );
    // A part on the back gets its new footprint from the back as well.
    let back: Vec<String> = root(generated)?
        .all("footprint")
        .filter(|f| {
            let prior = path(f).ok().and_then(|id| old.get(id));
            prior.is_some_and(|p| p.field("layer") == "B.Cu" && f.field("layer") == "F.Cu")
        })
        .map(|f| f.field("uuid").to_owned())
        .collect();
    let back: Vec<&str> = back.iter().map(String::as_str).collect();
    let generated = &flip::flip(generated, &back)?;
    let donor = root(generated)?;
    let mut poses = vec![];
    let mut linked = 0;
    for f in donor.all("footprint") {
        if let Some(existing) = old.get(path(f)?) {
            linked += 1;
            ensure!(
                property(existing, "Reference") == property(f, "Reference"),
                "reference mismatch on linked footprint"
            );
            // A part at another angle stays as it is unless its package changes.
            let Ok((xy, turns)) = pose(existing) else {
                continue;
            };
            let (at, now) = pose(f)?;
            if (xy, turns) != (at, now) {
                poses.push((f.field("uuid"), xy, (turns + 4 - now) % 4))
            }
        } else {
            ensure!(
                !refs.contains(property(f, "Reference").unwrap_or(""))
                    && !ids.contains(f.field("uuid")),
                "unlinked or conflicting PCB reference"
            );
        }
    }
    ensure!(!linked_only || linked > 0, "no matching schematic UUIDs");
    let positioned = edit::edit_pcb(generated, &poses, &[], &[], || {
        anyhow::bail!("unexpected UUID allocation")
    })?;
    let donor = root(&positioned)?;
    let mut codes = BTreeMap::new();
    let mut max_code = 0u32;
    let mut used = BTreeSet::new();
    for net in board.all("net") {
        ensure!(net.kids.len() == 3, "unsupported board net format");
        let code = net.arg(1).parse::<u32>()?;
        max_code = max_code.max(code);
        ensure!(
            codes.insert(net.arg(2), code).is_none() && used.insert(code),
            "ambiguous board nets"
        );
    }
    let mut extra = String::new();
    for net in donor.all("net").filter(|n| !n.arg(2).is_empty()) {
        if !codes.contains_key(net.arg(2)) {
            max_code = max_code.checked_add(1).context("net code overflow")?;
            codes.insert(net.arg(2), max_code);
            if !board.named_nets() {
                extra.push_str(&format!("\n(net {max_code} {})", net.kids[2].s));
            }
        }
    }
    let mut patches = vec![];
    let mut diff = vec![];
    for f in donor.all("footprint") {
        let id = path(f)?;
        let reference = property(f, "Reference").context("missing reference")?;
        let prior = old.remove(id);
        let redraw = prior.is_some_and(|p| refresh.contains(p.arg(1)));
        if !refresh.is_empty() && !redraw {
            continue;
        }
        let before = prior.map(summary);
        let after = summary(f);
        let desired = pad_nets(f)?;
        let nets_changed = if let Some(prev) = prior {
            pad_nets(prev)? != desired
        } else {
            true
        };
        let types = prior
            .filter(|prev| prev.arg(1) == f.arg(1) && !redraw && !protected(&board, prev))
            .map_or(vec![], |prev| new_types(prev, f));
        if before.as_ref() == Some(&after) && !nets_changed && types.is_empty() && !redraw {
            continue;
        }
        let types_changed = !types.is_empty();
        let mut local = vec![];
        let local_range = |r: Range<usize>| r.start - f.r.start..r.end - f.r.start;
        for (_, pad) in slots(f) {
            let net = pad.all("net").next().context("missing pad net")?;
            let code = codes.get(net.arg(2)).context("unresolved net")?;
            if board.named_nets() {
                local.push((
                    local_range(net.r.clone()),
                    format!("(net {})", net.kids[2].s),
                ))
            } else {
                local.push((local_range(net.kids[1].r.clone()), code.to_string()));
            }
        }
        let action = if let Some(prev) = prior {
            ensure!(
                !protected(&board, prev),
                "{reference} is a protected footprint: it is locked, in a group or part of the board edge. Unlock or ungroup it in KiCad first"
            );
            if prev.arg(1) == f.arg(1) && !redraw {
                ensure!(
                    pad_nets(prev)?.keys().eq(desired.keys()),
                    "incompatible pad numbers for {reference}"
                );
                // A field-only edit must also preserve any custom pad or silkscreen geometry.
                for key in std::iter::once("Value").chain(value::FIELDS) {
                    let Some(next) = f.all("property").find(|p| p.arg(1) == key) else {
                        continue;
                    };
                    if let Some(current) = prev.all("property").find(|p| p.arg(1) == key) {
                        if current.arg(2) != next.arg(2) {
                            patches.push((
                                current.kids.get(2).context("malformed property")?.r.clone(),
                                next.kids[2].s.to_string(),
                            ))
                        }
                    } else {
                        let end = prev.r.end - 1;
                        patches.push((end..end, format!(" {}", next.s)))
                    }
                }
                for (at, kind) in types {
                    patches.push((at, json!(kind).to_string()));
                }
                if nets_changed {
                    let generated = slots(f);
                    for (slot, pad) in slots(prev) {
                        let net = pad.all("net").next().context("missing old pad net")?;
                        let name = desired[&slot];
                        let new = generated
                            .iter()
                            .find(|(s, _)| *s == slot)
                            .and_then(|(_, p)| p.all("net").next())
                            .context("missing net")?;
                        patches.push((
                            net.r.clone(),
                            if board.named_nets() {
                                format!("(net {})", new.kids[2].s)
                            } else {
                                format!("(net {} {})", codes[name], new.kids[2].s)
                            },
                        ));
                    }
                }
            } else {
                let same = pose(prev).with_context(|| {
                    format!("{reference} stands at an odd angle. Turn it to 0, 90, 180 or 270 degrees before you change its footprint")
                })? == pose(f)?;
                ensure!(same, "package pose changed");
                let previous = slots(prev);
                let mut pairs = vec![(f, prev)];
                for (slot, new) in slots(f) {
                    // Another package can have more or fewer pads for one pin.
                    if let Some((_, original)) = previous.iter().find(|(s, _)| *s == slot) {
                        pairs.push((new, original));
                    }
                }
                for (new, original) in pairs {
                    let uid = original
                        .all("uuid")
                        .next()
                        .context("missing original UUID")?;
                    let target = new.all("uuid").next().context("missing generated UUID")?;
                    local.push((local_range(target.r.clone()), uid.s.into()));
                }
                patches.push((prev.r.clone(), edit::apply(f.s, local)?));
            }
            "change"
        } else {
            extra.push_str(&edit::apply(f.s, local)?);
            "add"
        };
        diff.push(json!({"action":action,"symbol_id":symbol(id),"reference":reference,"before":before,"after":after,"nets_changed":nets_changed,"pin_types_changed":types_changed,"footprint_changed":prior.is_some_and(|p| redraw || p.arg(1) != f.arg(1)),"xy_nm":pose(f)?.0,"rotation":u16::from(pose(f)?.1)*90}));
    }
    for (id, prev) in old {
        if !remove.contains(symbol(id)) {
            continue;
        }
        ensure!(
            !protected(&board, prev),
            "cannot remove protected footprint"
        );
        patches.push((prev.r.clone(), String::new()));
        diff.push(json!({"action":"remove","symbol_id":symbol(id),"reference":property(prev,"Reference"),"before":summary(prev)}));
    }
    let end = board.r.end - 1;
    patches.push((end..end, extra));
    Ok((edit::apply(pcb, patches)?, json!(diff)))
}

#[cfg(test)]
mod tests {
    use super::*;
    const SOURCE: &str = r#"(kicad_pcb(version 20241229)
 (net 0 "")(net 8 "V")
 (footprint "Demo:A" (layer "F.Cu")(uuid "00000000-0000-4000-8000-000000000002")
 (path "/00000000-0000-4000-8000-000000000001")(at 17 35 90)
 (property "Reference" "C1")(property "Value" "1u")
 (pad "1" smd rect(net 8 "V")))
 (footprint "Demo:Fixed"(locked yes)(uuid "other")(layer "B.Cu")(at 5 6))
 (segment (start 1 2)(end 3 4)(net 8))(zone (net 8)(name "plane")))"#;
    #[test]
    fn sync_preserves_board_and_respects_protection() {
        let donor = SOURCE
            .replace("1u", "2u")
            .replace("(net 8", "(net 1")
            .replace(
                r#"(footprint "Demo:Fixed"(locked yes)(uuid "other")(layer "B.Cu")(at 5 6))"#,
                "",
            );
        let merge = |s: &str| synchronize(s, &donor, &BTreeSet::new());
        let (board, diff) = merge(SOURCE).unwrap();
        assert_eq!(board, SOURCE.replace("1u", "2u"));
        assert_eq!(diff[0]["rotation"], 90);
        assert_eq!(diff[0]["nets_changed"], false);
        assert!(merge(&SOURCE.replace("(at 17", "(locked yes)(at 17")).is_err());
        assert!(merge(&SOURCE.replace("(at 17", "(path bad)(at 17")).is_err());
        assert!(merge(&SOURCE.replace("(at 17", "(group (id protected))(at 17")).is_err());
    }
}
