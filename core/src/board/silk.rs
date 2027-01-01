//! Text of parts on the silkscreen, clear of parts, pads, lines and other text.
use super::edit::{Patches, apply};
use super::*;

type Area = [[i64; 2]; 2];
const GAP: i64 = 150_000;
/// Room every text keeps to pads, lines and other text, also one that stays where
/// it is. A courtyard has its own margin.
const KEEP: i64 = 100_000;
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
/// A visible text field of a part, such as its reference or its value.
struct Text<'a, 'b> {
    field: &'a Node<'b>,
    chars: usize,
    size: f64,
    area: Area,
}
struct Part<'a, 'b> {
    node: &'a Node<'b>,
    name: String,
    back: bool,
    body: Option<Area>,
    pads: Vec<(Area, bool)>,
    /// Lines and fixed text on the silkscreen. They can reach past the courtyard.
    marks: Vec<Area>,
    texts: Vec<Text<'a, 'b>>,
}
fn is_hidden(n: &Node) -> bool {
    let hide = |n: &Node| n.s == "hide" || (n.tag() == "hide" && n.arg(1) != "no");
    n.kids.iter().any(hide) || n.all("effects").any(|e| e.kids.iter().any(hide))
}
fn text_size(n: &Node) -> f64 {
    n.all("effects")
        .flat_map(|e| e.all("font"))
        .flat_map(|f| f.all("size"))
        .next()
        .and_then(|s| s.arg(1).parse().ok())
        .unwrap_or(1.)
}
/// The areas a drawn item covers, one for each side of a rectangle, so that a
/// frame does not block the room inside it.
fn drawn(n: &Node, place: &dyn Fn([i64; 2]) -> [i64; 2]) -> Result<Vec<Area>> {
    let at = |key: &str| n.all(key).next().map(pos).transpose();
    let mut lines: Vec<Vec<[i64; 2]>> = vec![];
    match n.tag().split_once('_').map_or("", |t| t.1) {
        "line" => lines.push([at("start")?, at("end")?].into_iter().flatten().collect()),
        "arc" => lines.push(
            [at("start")?, at("mid")?, at("end")?]
                .into_iter()
                .flatten()
                .collect(),
        ),
        "rect" => {
            if let (Some(a), Some(b)) = (at("start")?, at("end")?) {
                let c = corners([a, b]);
                lines.extend((0..4).map(|i| vec![c[i], c[(i + 1) % 4]]));
            }
        }
        "circle" => {
            if let (Some(c), Some(e)) = (at("center")?, at("end")?) {
                let r = ((e[0] - c[0]) as f64).hypot((e[1] - c[1]) as f64) as i64;
                lines.push(corners([c.map(|v| v - r), c.map(|v| v + r)]).to_vec());
            }
        }
        "poly" => lines.push(
            n.all("pts")
                .flat_map(|p| p.all("xy"))
                .map(pos)
                .collect::<Result<_>>()?,
        ),
        _ => (),
    }
    let width = n
        .all("stroke")
        .flat_map(|s| s.all("width"))
        .next()
        .and_then(|w| w.arg(1).parse::<f64>().ok())
        .unwrap_or(0.);
    let half = (width * 5e5) as i64;
    Ok(lines
        .into_iter()
        .filter_map(|l| around(l.into_iter().map(place)))
        .map(|[lo, hi]| [lo.map(|v| v - half), hi.map(|v| v + half)])
        .collect())
}
/// The area of a text that is not a field. KiCad anchors it left, right or centred.
fn fixed_text(n: &Node, turn: f64, place: &dyn Fn([i64; 2]) -> [i64; 2]) -> Result<Option<Area>> {
    let Some(at) = n.all("at").next() else {
        return Ok(None);
    };
    let text: String = serde_json::from_str(n.kids.get(1).map_or("", |k| k.s))
        .unwrap_or_else(|_| n.arg(1).to_owned());
    let chars = text.lines().map(|l| l.chars().count()).max().unwrap_or(0);
    if chars == 0 {
        return Ok(None);
    }
    let size = text_size(n);
    let [lo, hi] = text_area([0, 0], chars, size, false);
    let word = |w: &str| {
        n.all("effects")
            .flat_map(|e| e.all("justify"))
            .any(|j| j.kids.iter().any(|k| k.s == w))
    };
    let mut shift = [0, 0];
    if word("left") != word("right") {
        shift[0] = if word("left") != word("mirror") {
            hi[0]
        } else {
            lo[0]
        };
    }
    if word("top") != word("bottom") {
        shift[1] = if word("top") { hi[1] } else { lo[1] };
    }
    let rows = (text.lines().count() as i64 - 1) * (size * 1.6e6) as i64 / 2;
    let area =
        [[lo[0], lo[1] - rows], [hi[0], hi[1] + rows]].map(|p| [0, 1].map(|i| p[i] + shift[i]));
    let c = place(pos(at)?);
    Ok(around(corners(area).into_iter().map(|q| {
        let [x, y] = turned(q, turn);
        [c[0] + x, c[1] + y]
    })))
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
    let name = f
        .all("property")
        .find(|p| p.arg(1) == "Reference")
        .map_or("", |p| p.arg(2))
        .to_owned();
    let (mut marks, mut outline) = (vec![], vec![]);
    for k in f.kids.iter().filter(|k| k.tag().starts_with("fp_")) {
        let layer = k.field("layer");
        if layer.ends_with(".Fab") {
            outline.extend(drawn(k, &place)?);
        } else if !layer.ends_with(".SilkS") {
            continue;
        } else if k.tag() != "fp_text" {
            marks.extend(drawn(k, &place)?);
        } else if !is_hidden(k) {
            // The text comes second here: (fp_text user "ANT" ...).
            let turn = k.all("at").next().map(degrees).transpose()?.unwrap_or(0.);
            let chars = k.arg(2).replace("${REFERENCE}", &name).chars().count();
            let [lo, hi] = text_area([0, 0], chars, text_size(k), false);
            if let Some(at) = k.all("at").next() {
                let c = place(pos(at)?);
                marks.extend(around(corners([lo, hi]).into_iter().map(|q| {
                    let [x, y] = turned(q, turn);
                    [c[0] + x, c[1] + y]
                })));
            }
        }
    }
    // Without a courtyard the pads and the drawn outline show where the part is.
    let body = placement::Bounds::courtyard(f)
        .ok()
        .and_then(|b| around(corners(b.corners()).into_iter().map(place)))
        .or_else(|| {
            let all = pads.iter().map(|p| &p.0).chain(&marks).chain(&outline);
            around(all.flatten().copied())
        });
    let mut texts = vec![];
    for field in f.all("property") {
        if !field.field("layer").ends_with(".SilkS") || is_hidden(field) || field.arg(2).is_empty()
        {
            continue;
        }
        let Some(at) = field.all("at").next() else {
            continue;
        };
        let size = text_size(field);
        let chars = field.arg(2).chars().count();
        let upright = (45. ..135.).contains(&degrees(at)?.rem_euclid(180.));
        texts.push(Text {
            field,
            chars,
            size,
            area: text_area(place(pos(at)?), chars, size, upright),
        });
    }
    Ok(Part {
        node: f,
        name,
        back,
        body,
        pads,
        marks,
        texts,
    })
}

/// Move references, values and other fields that lie on a part, a pad, silkscreen
/// lines, other text or the board edge to a free place beside their part. A text
/// that fits nowhere is hidden, and stays in the assembly drawing. `only` limits
/// this to some parts.
pub fn tidy_references(s: &str, only: Option<&[&str]>) -> Result<(String, Value)> {
    let n = root(s)?;
    let parts = n.all("footprint").map(read).collect::<Result<Vec<_>>>()?;
    let board = layout::outline_area(&n).ok();
    // Text and lines drawn on the board itself, with their side.
    let mut fixed: Vec<(Area, bool)> = vec![];
    for k in n.kids.iter().filter(|k| k.tag().starts_with("gr_")) {
        let layer = k.field("layer");
        if !layer.ends_with(".SilkS") || is_hidden(k) {
            continue;
        }
        let back = layer.starts_with("B.");
        if k.tag() == "gr_text" {
            let turn = k
                .all("at")
                .next()
                .map(degrees)
                .transpose()?
                .unwrap_or_default();
            fixed.extend(fixed_text(k, turn, &|p| p)?.map(|a| (a, back)));
        } else {
            fixed.extend(drawn(k, &|p| p)?.into_iter().map(|a| (a, back)));
        }
    }
    let mut texts: Vec<Vec<Option<Area>>> = parts
        .iter()
        .map(|p| p.texts.iter().map(|t| Some(t.area)).collect())
        .collect();
    let mut patches: Patches = vec![];
    let (mut moved, mut hidden) = (vec![], vec![]);
    // References first, as they matter most. Then large parts, because their text
    // has the fewest places.
    let mut order: Vec<(usize, usize)> = parts
        .iter()
        .enumerate()
        .flat_map(|(i, p)| (0..p.texts.len()).map(move |t| (i, t)))
        .collect();
    order.sort_by_key(|&(i, t)| {
        (
            parts[i].texts[t].field.arg(1) != "Reference",
            std::cmp::Reverse(parts[i].body.map_or(0, |[lo, hi]| {
                i128::from(hi[0] - lo[0]) * i128::from(hi[1] - lo[1])
            })),
        )
    });
    for (i, t) in order {
        let p = &parts[i];
        let (text, Some(body)) = (&p.texts[t], p.body) else {
            continue;
        };
        let field = text.field;
        if only.is_some_and(|o| !o.contains(&p.node.field("uuid")))
            || locked(p.node)
            || p.name.is_empty()
        {
            continue;
        }
        let clear = |a: &Area| {
            let near = [a[0].map(|v| v - KEEP), a[1].map(|v| v + KEEP)];
            board.is_none_or(|b| (0..2).all(|k| a[0][k] > b[k][0] + GAP && a[1][k] < b[k][1] - GAP))
                && !fixed
                    .iter()
                    .any(|(b, back)| *back == p.back && meets(&near, b))
                && parts.iter().enumerate().all(|(j, q)| {
                    let same = q.back == p.back;
                    !(same
                        && (q.body.is_some_and(|b| meets(a, &b))
                            || q.marks.iter().any(|b| meets(&near, b))
                            || texts[j].iter().enumerate().any(|(u, b)| {
                                (i, t) != (j, u) && b.is_some_and(|b| meets(&near, &b))
                            })))
                        && !q
                            .pads
                            .iter()
                            .any(|(b, through)| (*through || same) && meets(&near, b))
                })
        };
        if clear(&text.area) {
            continue;
        }
        let label = match field.arg(1) {
            "Reference" => p.name.clone(),
            other => format!("{} {}", p.name, other.to_lowercase()),
        };
        // Beside the part and everything drawn with it.
        let [lo, hi] = around([body].iter().chain(&p.marks).flatten().copied()).unwrap_or(body);
        let mid = [0, 1].map(|k| (lo[k] + hi[k]) / 2);
        let sizes = if text.size > SMALL {
            vec![text.size, SMALL]
        } else {
            vec![text.size]
        };
        let found = sizes.into_iter().find_map(|size| {
            let flat = text_area([0, 0], text.chars, size, false)[1];
            let up = text_area([0, 0], text.chars, size, true)[1];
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
                let area = text_area(at, text.chars, size, upright);
                clear(&area).then_some((at, upright, size, area))
            })
        });
        let Some((at, upright, size, area)) = found else {
            let layer = field.all("layer").next().context("text layer")?;
            patches.push((layer.r.end..layer.r.end, " (hide yes)".into()));
            texts[i][t] = None;
            hidden.push(label);
            continue;
        };
        texts[i][t] = Some(area);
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
        if size < text.size {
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
        moved.push(label);
    }
    if patches.is_empty() {
        return Ok((s.to_owned(), Value::Null));
    }
    Ok((
        apply(s, patches)?,
        json!({"moved":moved,"hidden":hidden,"note":"Text was moved clear of parts, pads, silkscreen lines and other text. Hidden ones had no room and stay on the assembly drawing"}),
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
    const SIZE: &str = "(effects (font (size 1 1)(thickness 0.15)))";
    fn moved(s: &str) -> Result<Value> {
        let (text, report) = tidy_references(s, None)?;
        // The result is stable: nothing overlaps any more.
        assert_eq!(tidy_references(&text, None)?.1, Value::Null);
        Ok(report["moved"].clone())
    }
    #[test]
    fn a_part_without_courtyard_is_tidied_too() -> Result<()> {
        let bare = part("R2", 10., 11.8).replace("F.CrtYd", "F.Fab");
        assert_eq!(
            moved(&board(&(part("R1", 10., 10.) + &bare)))?,
            json!(["R2"])
        );
        // Text that lies on a part without a courtyard moves as well.
        let bare = part("R1", 10., 10.).replace("F.CrtYd", "F.Fab");
        assert_eq!(
            moved(&board(&(bare + &part("R2", 10., 11.8))))?,
            json!(["R2"])
        );
        Ok(())
    }
    #[test]
    fn value_text_moves_like_a_reference() -> Result<()> {
        let value = format!(r#"(property "Value" "100nF" (at 0 1.4 0)(layer "F.SilkS"){SIZE})"#);
        let with = part("R1", 10., 10.).replace("(fp_rect", &format!("{value}(fp_rect"));
        let below = part("R2", 10., 11.8).replace("(at 0 -1.4 0)", "(at 0 1.4 0)");
        assert_eq!(
            moved(&board(&(with.clone() + &below)))?,
            json!(["R1 value"])
        );
        // On the fabrication layer it is not printed and stays.
        let fab = with.replace(
            r#"(at 0 1.4 0)(layer "F.SilkS")"#,
            r#"(at 0 1.4 0)(layer "F.Fab")"#,
        );
        assert_eq!(moved(&board(&(fab + &below)))?, Value::Null);
        Ok(())
    }
    #[test]
    fn text_keeps_clear_of_board_text_and_lines() -> Result<()> {
        let text = |at: &str, more: &str| {
            format!(
                r#"(gr_text "VER 1" (at {at})(layer "F.SilkS")(effects (font (size 1 1)(thickness 0.15)){more}))"#
            )
        };
        let r = part("R1", 10., 10.);
        assert_eq!(
            moved(&board(&(r.clone() + &text("10 8.6 0", ""))))?,
            json!(["R1"])
        );
        // The anchor is the left end, so this one only starts beside R1, or reaches it.
        let left = "(justify left)";
        assert_eq!(
            moved(&board(&(r.clone() + &text("12 8.6 0", left))))?,
            Value::Null
        );
        assert_eq!(
            moved(&board(&(r.clone() + &text("6 8.6 0", left))))?,
            json!(["R1"])
        );
        // The other side of the board does not matter.
        let back = text("10 8.6 0", "").replace("F.SilkS", "B.SilkS");
        assert_eq!(moved(&board(&(r.clone() + &back)))?, Value::Null);
        // A frame blocks where it is drawn, not the room inside it.
        let frame = |y: f64| {
            format!(
                r#"(gr_rect (start 5 {y})(end 15 15)(stroke (width 0.12)(type solid))(layer "F.SilkS"))"#
            )
        };
        assert_eq!(moved(&board(&(r.clone() + &frame(5.))))?, Value::Null);
        assert_eq!(moved(&board(&(r + &frame(8.6))))?, json!(["R1"]));
        Ok(())
    }
    #[test]
    fn text_keeps_clear_of_lines_outside_a_courtyard() -> Result<()> {
        let line = r#"(fp_line (start -1 -3.4)(end 1 -3.4)(stroke (width 0.12)(type solid))(layer "F.SilkS"))(fp_rect"#;
        let long = part("D4", 10., 15.).replace("(fp_rect", line);
        let above = part("R1", 10., 10.).replace("(at 0 -1.4 0)", "(at 0 1.5 0)");
        assert_eq!(moved(&board(&(above + &long)))?, json!(["R1"]));
        Ok(())
    }
}
