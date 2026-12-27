//! Reference text on the silkscreen, clear of parts, pads and other text.
use super::edit::{Patches, apply};
use super::*;

type Area = [[i64; 2]; 2];
const GAP: i64 = 150_000;
/// Smaller text prints badly.
const SMALL: f64 = 0.8;
const STROKE: f64 = 0.12;

fn meets(a: &Area, b: &Area) -> bool {
    (0..2).all(|i| a[0][i] < b[1][i] && b[0][i] < a[1][i])
}
fn around(points: impl Iterator<Item = [i64; 2]>) -> Option<Area> {
    points.fold(None, |a: Option<Area>, p| {
        let [lo, hi] = a.unwrap_or([p, p]);
        Some([
            [0, 1].map(|i| lo[i].min(p[i])),
            [0, 1].map(|i| hi[i].max(p[i])),
        ])
    })
}
fn corners([lo, hi]: Area) -> [[i64; 2]; 4] {
    [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]
}
/// Text of this many letters around a centre.
fn text_area(at: [i64; 2], chars: usize, size: f64, upright: bool) -> Area {
    let long = ((chars as f64 * size * 0.95 + 0.15) * 5e5) as i64;
    let high = ((size + 0.15) * 5e5) as i64;
    let half = if upright { [high, long] } else { [long, high] };
    [
        [0, 1].map(|i| at[i] - half[i]),
        [0, 1].map(|i| at[i] + half[i]),
    ]
}
struct Part<'a, 'b> {
    node: &'a Node<'b>,
    name: String,
    back: bool,
    body: Option<Area>,
    pads: Vec<(Area, bool)>,
    field: Option<&'a Node<'b>>,
    text: Option<Area>,
    size: f64,
}
fn read<'a, 'b>(f: &'a Node<'b>) -> Result<Part<'a, 'b>> {
    let pose = f.all("at").next().context("missing footprint pose")?;
    let (origin, angle) = (pos(pose)?, degrees(pose)?);
    let place = |p: [i64; 2]| {
        let [x, y] = turned(p, angle);
        [origin[0] + x, origin[1] + y]
    };
    let back = f.field("layer") == "B.Cu";
    let mut pads = vec![];
    for p in f.all("pad") {
        let (Some(at), Some(size)) = (p.all("at").next(), p.all("size").next()) else {
            continue;
        };
        let half = pos(size)?.map(|v| v / 2 + 50_000);
        let turn = degrees(at)?;
        let c = place(pos(at)?);
        let area = around(corners([half.map(|v| -v), half]).into_iter().map(|q| {
            let [x, y] = turned(q, turn);
            [c[0] + x, c[1] + y]
        }));
        pads.push((area.context("pad size")?, p.arg(2).contains("thru")));
    }
    // Courtyards of odd shapes are left out. Their pads still count.
    let body = placement::Bounds::courtyard(f)
        .ok()
        .and_then(|b| around(corners(b.corners()).into_iter().map(place)));
    let field = f.all("property").find(|p| p.arg(1) == "Reference");
    let shown = field.filter(|p| {
        let hide = |n: &Node| n.s == "hide" || (n.tag() == "hide" && n.arg(1) != "no");
        let hidden = p.kids.iter().any(hide) || p.all("effects").any(|e| e.kids.iter().any(hide));
        p.field("layer").ends_with(".SilkS") && !hidden && p.all("at").next().is_some()
    });
    let name = field.map_or("", |p| p.arg(2)).to_owned();
    let size = shown
        .and_then(|p| {
            p.all("effects")
                .next()?
                .all("font")
                .next()?
                .all("size")
                .next()
        })
        .map_or(1., |s| s.arg(1).parse().unwrap_or(1.));
    let text = match shown {
        None => None,
        Some(p) => {
            let at = p.all("at").next().context("text position")?;
            let upright = (45. ..135.).contains(&degrees(at)?.rem_euclid(180.));
            Some(text_area(
                place(pos(at)?),
                name.chars().count(),
                size,
                upright,
            ))
        }
    };
    Ok(Part {
        node: f,
        name,
        back,
        body,
        pads,
        field: shown,
        text,
        size,
    })
}

/// Move references that lie on a part, a pad, other text or the board edge to a
/// free place beside their part. A text that fits nowhere is hidden, and stays in
/// the assembly drawing. `only` limits this to some parts.
pub fn tidy_references(s: &str, only: Option<&[&str]>) -> Result<(String, Value)> {
    let n = root(s)?;
    let parts = n.all("footprint").map(read).collect::<Result<Vec<_>>>()?;
    let board = layout::outline_area(&n).ok();
    let mut texts: Vec<Option<Area>> = parts.iter().map(|p| p.text).collect();
    let mut patches: Patches = vec![];
    let (mut moved, mut hidden) = (vec![], vec![]);
    // Large parts first: their text has the fewest places.
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by_key(|&i| {
        std::cmp::Reverse(parts[i].body.map_or(0, |[lo, hi]| {
            i128::from(hi[0] - lo[0]) * i128::from(hi[1] - lo[1])
        }))
    });
    for i in order {
        let p = &parts[i];
        let (Some(field), Some(now), Some([lo, hi])) = (p.field, p.text, p.body) else {
            continue;
        };
        if only.is_some_and(|o| !o.contains(&p.node.field("uuid")))
            || locked(p.node)
            || p.name.is_empty()
        {
            continue;
        }
        let clear = |a: &Area| {
            board.is_none_or(|b| (0..2).all(|k| a[0][k] > b[k][0] + GAP && a[1][k] < b[k][1] - GAP))
                && parts.iter().enumerate().all(|(j, q)| {
                    let body = (q.back == p.back).then_some(q.body).flatten();
                    !body.is_some_and(|b| meets(a, &b))
                        && !q
                            .pads
                            .iter()
                            .any(|(b, through)| (*through || q.back == p.back) && meets(a, b))
                        && (i == j || q.back != p.back || !texts[j].is_some_and(|b| meets(a, &b)))
                })
        };
        if clear(&now) {
            continue;
        }
        let chars = p.name.chars().count();
        let mid = [0, 1].map(|k| (lo[k] + hi[k]) / 2);
        let sizes = if p.size > SMALL {
            vec![p.size, SMALL]
        } else {
            vec![p.size]
        };
        let found = sizes.into_iter().find_map(|size| {
            let flat = text_area([0, 0], chars, size, false)[1];
            let up = text_area([0, 0], chars, size, true)[1];
            let mut spots = vec![];
            for slide in [0, -1, 1, -2, 2] {
                for far in [GAP, 5 * GAP] {
                    let x = mid[0] + slide * (hi[0] - lo[0]) / 4;
                    let y = mid[1] + slide * (hi[1] - lo[1]) / 4;
                    spots.extend([
                        ([x, lo[1] - far - flat[1]], false),
                        ([x, hi[1] + far + flat[1]], false),
                        ([hi[0] + far + flat[0], y], false),
                        ([lo[0] - far - flat[0], y], false),
                        ([lo[0] - far - up[0], y], true),
                        ([hi[0] + far + up[0], y], true),
                    ]);
                }
            }
            spots.into_iter().find_map(|(at, upright)| {
                let area = text_area(at, chars, size, upright);
                clear(&area).then_some((at, upright, size, area))
            })
        });
        let Some((at, upright, size, area)) = found else {
            let layer = field.all("layer").next().context("text layer")?;
            patches.push((layer.r.end..layer.r.end, " (hide yes)".into()));
            texts[i] = None;
            hidden.push(p.name.clone());
            continue;
        };
        texts[i] = Some(area);
        let pose = p.node.all("at").next().context("missing footprint pose")?;
        let origin = pos(pose)?;
        let local = turned([at[0] - origin[0], at[1] - origin[1]], -degrees(pose)?);
        let place = field.all("at").next().context("text position")?;
        patches.push((
            place.r.clone(),
            format!(
                "(at {} {})",
                edit::point(local)?,
                if upright { 90 } else { 0 }
            ),
        ));
        if size < p.size {
            for font in field.all("effects").flat_map(|e| e.all("font")) {
                patches.extend(
                    font.all("size")
                        .map(|v| (v.r.clone(), format!("(size {size} {size})"))),
                );
                patches.extend(
                    font.all("thickness")
                        .map(|v| (v.r.clone(), format!("(thickness {STROKE})"))),
                );
            }
        }
        // The new place is the middle of the text.
        for e in field.all("effects") {
            for j in e.all("justify") {
                let mirror = if j.kids.iter().any(|k| k.s == "mirror") {
                    "(justify mirror)"
                } else {
                    ""
                };
                patches.push((j.r.clone(), mirror.into()));
            }
        }
        moved.push(p.name.clone());
    }
    if patches.is_empty() {
        return Ok((s.to_owned(), Value::Null));
    }
    Ok((
        apply(s, patches)?,
        json!({"moved":moved,"hidden":hidden,"note":"References were moved clear of parts, pads and other text. Hidden ones had no room and stay on the assembly drawing"}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn part(name: &str, x: f64, y: f64) -> String {
        format!(
            r#"(footprint "R" (layer "F.Cu")(uuid "{name}")(at {x} {y})(property "Reference" "{name}" (at 0 -1.4 0)(layer "F.SilkS")(effects (font (size 1 1)(thickness 0.15))))(fp_rect (start -1.5 -0.8)(end 1.5 0.8)(layer "F.CrtYd"))(pad "1" smd rect (at -0.8 0)(size 0.8 1)(layers "F.Cu")))"#
        )
    }
    fn board(parts: &str) -> String {
        format!(
            r#"(kicad_pcb (version 20260206)(gr_rect (start 0 0)(end 40 40)(layer "Edge.Cuts")){parts})"#
        )
    }
    #[test]
    fn text_moves_off_a_neighbour_and_stays_when_clear() -> Result<()> {
        let far = board(&(part("R1", 10., 10.) + &part("R2", 10., 20.)));
        assert_eq!(tidy_references(&far, None)?, (far.clone(), Value::Null));
        // R2 sits right below R1, so its text lies on R1.
        let near = board(&(part("R1", 10., 10.) + &part("R2", 10., 11.8)));
        let (text, report) = tidy_references(&near, None)?;
        assert_eq!(report["moved"], json!(["R2"]));
        // The result is stable and nothing overlaps any more.
        assert_eq!(tidy_references(&text, None)?.1, Value::Null);
        assert_eq!(tidy_references(&near, Some(&["R1"]))?.1, Value::Null);
        Ok(())
    }
    #[test]
    fn text_without_room_is_hidden() -> Result<()> {
        let grid: String = (0..49)
            .map(|i| {
                part(
                    &format!("R{}", i + 1),
                    10. + (i % 7) as f64 * 3.1,
                    10. + (i / 7) as f64 * 1.7,
                )
            })
            .collect();
        let (text, report) = tidy_references(&board(&grid), None)?;
        assert!(!report["hidden"].as_array().unwrap().is_empty());
        assert_eq!(tidy_references(&text, None)?.1, Value::Null);
        Ok(())
    }
}
