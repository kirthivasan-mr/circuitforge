//! Blocks in lines with common edges, as on a sheet somebody drew with care. The
//! parts of a block stand in rows, and wired parts move together.
use super::{neat::*, *};
use crate::board::page;
use std::collections::BTreeMap;

const GRID: f64 = 1.27;
/// Between the parts of a block, between blocks, and from the paper edge.
const PARTS: f64 = 5.08;
const BLOCKS: f64 = 5.08;
const EDGE: f64 = 15.24;
/// Room for the title of the sheet above the blocks.
const HEAD: f64 = 11.43;
const HEAD_SIZE: f64 = 5.08;
/// Inside a frame: above the parts, where its title is, and on the other sides.
const TOP: f64 = 7.62;
const SIDE: f64 = 3.81;
/// Longer rows of parts get a second line.
const ROW: f64 = 200.;
/// Rows up to one of these lengths are joined.
const SHORT: [f64; 7] = [0., 70., 95., 120., 145., 170., 200.];
const CAPS: [f64; 8] = [999., 60., 75., 90., 105., 120., 135., 150.];

fn up(v: f64) -> f64 {
    (v / GRID - 1e-6).ceil() * GRID
}
fn near(v: f64) -> f64 {
    (v / GRID).round() * GRID
}

/// Parts joined by wires, with their labels and power symbols.
struct Item {
    kids: Vec<usize>,
    area: Area,
    /// The origin of the largest part, by which rows are lined up.
    at: [f64; 2],
}
/// Rows from top to bottom in the order the parts were placed. Returns the place of
/// each item from the corner of the block, and the size they need.
fn rows(items: &[Item], short: f64) -> (Vec<[f64; 2]>, [f64; 2]) {
    let high = |i: &usize| items[*i].area[1][1] - items[*i].area[0][1];
    let wide = |i: &usize| items[*i].area[1][0] - items[*i].area[0][0];
    let mut place = vec![[0.; 2]; items.len()];
    let mut all: Vec<usize> = (0..items.len()).collect();
    all.sort_by(|a, b| items[*a].at[0].total_cmp(&items[*b].at[0]));
    let mut heights: Vec<f64> = all.iter().map(high).collect();
    heights.sort_by(f64::total_cmp);
    let usual = heights[heights.len() / 2];
    // A large part stands beside the rows of small ones, not in one of them.
    let (tall, mut small): (Vec<usize>, Vec<usize>) = all
        .iter()
        .partition(|i| items.len() > 2 && high(i) > 40. && high(i) > 1.5 * usual);
    let middle = small.iter().map(|i| items[*i].at[0]).sum::<f64>() / small.len().max(1) as f64;
    let (left, right): (Vec<_>, Vec<_>) = tall
        .into_iter()
        .partition(|i| small.is_empty() || items[*i].at[0] <= middle);
    let mut size = [0_f64; 2];
    let mut x = 0.;
    let column = |i: usize, place: &mut Vec<[f64; 2]>, x: &mut f64, size: &mut [f64; 2]| {
        place[i] = [*x, 0.];
        *x += up(wide(&i)) + PARTS;
        *size = [*x - PARTS, size[1].max(high(&i))];
    };
    for i in left {
        column(i, &mut place, &mut x, &mut size);
    }
    small.sort_by(|a, b| {
        let (a, b) = (items[*a].at, items[*b].at);
        a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0]))
    });
    let mut lines: Vec<Vec<usize>> = vec![];
    for i in small {
        match lines
            .last_mut()
            .filter(|l| items[i].at[1] - items[l[0]].at[1] < 10.)
        {
            Some(line) => line.push(i),
            None => lines.push(vec![i]),
        }
    }
    // Short rows that follow each other share a line, or blocks get tall and empty.
    let long = |l: &Vec<usize>| l.iter().map(|i| up(wide(i)) + PARTS).sum::<f64>();
    let mut joined: Vec<Vec<usize>> = vec![];
    for mut line in lines {
        line.sort_by(|a, b| items[*a].at[0].total_cmp(&items[*b].at[0]));
        match joined.last_mut().filter(|l| long(l) + long(&line) <= short) {
            Some(last) => last.extend(line),
            None => joined.push(line),
        }
    }
    let (from, mut y, mut end) = (x, 0., x);
    for mut line in joined {
        while !line.is_empty() {
            let mut used = 0.;
            let fit = line
                .iter()
                .take_while(|i| {
                    used += up(wide(i)) + PARTS;
                    used <= ROW + PARTS
                })
                .count()
                .max(1);
            let row: Vec<usize> = line.drain(..fit).collect();
            // Every origin on one line, so pins and wires line up as well.
            let above = |i: &usize| items[*i].at[1] - items[*i].area[0][1];
            let line_y = row.iter().map(above).fold(0., f64::max);
            let below = row.iter().map(|i| high(i) - above(i)).fold(0., f64::max);
            let mut x = from;
            for i in row {
                place[i] = [x, y + line_y - above(&i)];
                x += up(wide(&i)) + PARTS;
            }
            end = f64::max(end, x);
            y += up(line_y + below) + PARTS;
        }
    }
    if y > 0. {
        x = end;
        size = [x - PARTS, size[1].max(y - PARTS)];
    }
    for i in right {
        column(i, &mut place, &mut x, &mut size);
    }
    (place, size)
}

struct Column {
    wide: f64,
    high: f64,
    blocks: Vec<usize>,
}
struct Line {
    high: f64,
    columns: Vec<Column>,
}
impl Line {
    fn wide(&self) -> f64 {
        self.columns.iter().map(|c| c.wide + BLOCKS).sum::<f64>() - BLOCKS
    }
}
/// Fill lines with blocks. Low blocks stand on one another beside a high one.
/// `limits` holds the width of lines that end above the title block of the sheet.
fn fill(
    sizes: &[[f64; 2]],
    order: &[usize],
    anywhere: bool,
    wide: f64,
    limits: &BTreeMap<usize, f64>,
) -> Option<Vec<Line>> {
    let mut lines: Vec<Line> = vec![];
    'block: for &b in order {
        let [w, h] = sizes[b];
        let from = if anywhere {
            0
        } else {
            lines.len().saturating_sub(1)
        };
        for (i, line) in lines.iter_mut().enumerate().skip(from) {
            let room = limits.get(&i).copied().unwrap_or(wide);
            let used = line.wide();
            let high = line.high;
            if let Some(c) = line
                .columns
                .iter_mut()
                .find(|c| c.high + BLOCKS + h <= high + 0.01 && used + (w - c.wide).max(0.) <= room)
            {
                c.high += BLOCKS + h;
                c.wide = c.wide.max(w);
                c.blocks.push(b);
                continue 'block;
            }
            if used + BLOCKS + w <= room {
                line.high = high.max(h);
                line.columns.push(Column {
                    wide: w,
                    high: h,
                    blocks: vec![b],
                });
                continue 'block;
            }
        }
        if w > limits.get(&lines.len()).copied().unwrap_or(wide) {
            return None;
        }
        lines.push(Line {
            high: h,
            columns: vec![Column {
                wide: w,
                high: h,
                blocks: vec![b],
            }],
        });
    }
    Some(lines)
}
/// Frames for all blocks on one sheet, or none when they do not fit.
fn pack(sizes: &[[f64; 2]], sheet: [f64; 2]) -> Option<Vec<Area>> {
    let wide = ((sheet[0] - 2. * EDGE) / GRID).floor() * GRID;
    let bottom = sheet[1] - EDGE;
    let title = [page::TITLE[0], sheet[1] - page::TITLE[1] - 2.54];
    let given: Vec<usize> = (0..sizes.len()).collect();
    let mut sorted = given.clone();
    sorted.sort_by(|a, b| sizes[*b][1].total_cmp(&sizes[*a][1]));
    let mut best: Option<(f64, Vec<Area>)> = None;
    for (order, anywhere) in [(&given, false), (&given, true), (&sorted, true)] {
        let mut limits = BTreeMap::new();
        let lines = 'fit: loop {
            let Some(lines) = fill(sizes, order, anywhere, wide, &limits) else {
                break None;
            };
            let mut y = EDGE + HEAD;
            for (i, line) in lines.iter().enumerate() {
                y += line.high;
                if y > title[1] && !limits.contains_key(&i) {
                    limits.insert(i, ((wide - title[0]) / GRID).floor() * GRID);
                    continue 'fit;
                }
                if y > bottom {
                    break 'fit None;
                }
                y += BLOCKS;
            }
            break Some((lines, y));
        };
        let Some((lines, end)) = lines else {
            continue;
        };
        if best.as_ref().is_some_and(|b| b.0 <= end) {
            continue;
        }
        let mut out = vec![[[0.; 2]; 2]; sizes.len()];
        let mut y = EDGE + HEAD;
        for (i, line) in lines.iter().enumerate() {
            let room = limits.get(&i).copied().unwrap_or(wide);
            let used = line.wide();
            // Lines share their left and right edge, unless one is nearly empty.
            let spare = if used > room * 0.5 { room - used } else { 0. };
            let net: f64 = line.columns.iter().map(|c| c.wide).sum();
            let (mut x, mut left) = (EDGE, spare);
            for (k, c) in line.columns.iter().enumerate() {
                let more = if k + 1 == line.columns.len() {
                    left
                } else {
                    (spare * c.wide / net / GRID).floor() * GRID
                };
                left -= more;
                let to = x + c.wide + more;
                let mut top = y;
                let each = ((line.high - c.high) / c.blocks.len() as f64 / GRID).floor() * GRID;
                for (j, &b) in c.blocks.iter().enumerate() {
                    let low = if j + 1 == c.blocks.len() {
                        y + line.high
                    } else {
                        top + sizes[b][1] + each
                    };
                    out[b] = [[x, top], [to, low]];
                    top = low + BLOCKS;
                }
                x = to + BLOCKS;
            }
            y += line.high + BLOCKS;
        }
        best = Some((end, out));
    }
    best.map(|b| b.1)
}

fn root_of(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// Draw the sheet again: `title` on top, one frame for each block, and nothing on
/// anything else. Only places change, never a connection.
pub(super) fn arrange(
    s: &str,
    groups: &[Group],
    title: &str,
    uuid: &mut dyn FnMut() -> Result<String>,
) -> Result<String> {
    let n = root(s)?;
    let sheet = scene(s)?;
    let mut blocks = blocks(&n, &sheet, groups);
    let marks = frame_marks(&n);
    let quoted_title = quoted(title)?;
    let mut patches = vec![];
    // Everything that has a place, with the points where it joins something else.
    let mut kids: Vec<usize> = vec![];
    let mut areas: Vec<Option<Area>> = vec![];
    let mut joints: Vec<Vec<[i64; 2]>> = vec![];
    let mut refs: Vec<Option<(String, [f64; 2])>> = vec![];
    let nm = |p: [f64; 2]| p.map(|v| (v * 1e6).round() as i64);
    for (i, k) in n.kids.iter().enumerate() {
        let (area, points, name) = match k.tag() {
            "symbol" => {
                let v = list(&sheet["symbols"])
                    .iter()
                    .find(|v| v["id"] == k.field("uuid"))
                    .context("symbol")?;
                let name = v["ref"].as_str().unwrap_or_default().to_owned();
                ensure!(v["locked"] != true, "{name} is locked");
                let at = two(&v["xy"]);
                let unit = v["unit"].as_f64().unwrap_or(1.) as u64;
                let body = list(&sheet["defs"])
                    .iter()
                    .find(|d| d["lib"] == v["lib"])
                    .and_then(|d| extent(d, v, unit))
                    .map_or([at, at], |e| e.all);
                let area = list(&v["fields"])
                    .iter()
                    .map(|f| field_area(v, f))
                    .fold(body, join);
                let pins = list(&v["pins"])
                    .iter()
                    .filter_map(|p| serde_json::from_value(p["xy_nm"].clone()).ok())
                    .collect();
                (area, pins, Some((name, at)))
            }
            "wire" => {
                let p = points(k);
                let area = p.iter().map(|p| [*p, *p]).reduce(join).context("wire")?;
                (area, p.into_iter().map(nm).collect(), None)
            }
            "junction" | "no_connect" => {
                let at = xy(k, "at");
                (
                    [at.map(|v| v - 0.7), at.map(|v| v + 0.7)],
                    vec![nm(at)],
                    None,
                )
            }
            "label" | "global_label" => {
                let (justify, size) = style(k);
                let v = json!({"kind":k.tag(),"xy":xy(k,"at"),"text":k.arg(1),"angle":angle(k),"justify":justify,"size":size});
                (label_area(&v), vec![nm(xy(k, "at"))], None)
            }
            "text" if marks.contains(&k.r.start) || is_head(k, &quoted_title) => {
                patches.push((k.r.clone(), String::new()));
                continue;
            }
            "rectangle" if marks.contains(&k.r.start) => {
                patches.push((k.r.clone(), String::new()));
                continue;
            }
            "text" | "rectangle" | "sheet" | "bus" | "bus_entry" | "polyline" | "image" | "arc"
            | "circle" | "text_box" | "table" | "group" | "hierarchical_label"
            | "netclass_flag" | "directive_label" | "rule_area" => anyhow::bail!(
                "the sheet has a {} that belongs to no block. Only sheets of parts, wires, labels and frames can be arranged",
                k.tag().replace('_', " ")
            ),
            _ => continue,
        };
        kids.push(i);
        areas.push(Some(area));
        joints.push(points);
        refs.push(name);
    }
    let mut parent: Vec<usize> = (0..kids.len()).collect();
    let mut at_point: BTreeMap<[i64; 2], usize> = BTreeMap::new();
    for (i, points) in joints.iter().enumerate() {
        for p in points {
            let other = *at_point.entry(*p).or_insert(i);
            let (a, b) = (root_of(&mut parent, i), root_of(&mut parent, other));
            parent[a] = b;
        }
    }
    for (i, k) in kids.iter().enumerate() {
        if n.kids[*k].tag() != "wire" || joints[i].len() != 2 {
            continue;
        }
        for (p, other) in &at_point {
            if interior(joints[i][0], joints[i][1], *p) {
                let (a, b) = (root_of(&mut parent, i), root_of(&mut parent, *other));
                parent[a] = b;
            }
        }
    }
    let mut clusters: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..kids.len() {
        let r = root_of(&mut parent, i);
        clusters.entry(r).or_default().push(i);
    }
    let mut inside: Vec<Vec<Item>> = (0..=blocks.len()).map(|_| vec![]).collect();
    for members in clusters.into_values() {
        let names: Vec<_> = members.iter().filter_map(|i| refs[*i].as_ref()).collect();
        let of = |r: &str| blocks.iter().position(|g| g.parts.iter().any(|p| p == r));
        let mut homes: Vec<usize> = names
            .iter()
            .filter(|(r, _)| !r.starts_with('#') || of(r).is_some())
            .map(|(r, _)| of(r).unwrap_or(blocks.len()))
            .collect();
        homes.sort_unstable();
        homes.dedup();
        if let [a, b, ..] = homes[..] {
            let title = |i: usize| blocks.get(i).map_or("no block", |g| &g.title);
            anyhow::bail!(
                "wires join parts of {} and {}. Join blocks with labels, so that each can be placed by itself",
                title(a),
                title(b)
            );
        }
        let size = |i: &usize| {
            let [a, b] = areas[*i].unwrap_or_default();
            (b[0] - a[0]) * (b[1] - a[1])
        };
        let main = members
            .iter()
            .filter(|i| refs[**i].is_some())
            .max_by(|a, b| {
                let real = |i: &usize| !refs[*i].as_ref().unwrap().0.starts_with('#');
                real(a).cmp(&real(b)).then(size(a).total_cmp(&size(b)))
            });
        let area = members
            .iter()
            .filter_map(|i| areas[*i])
            .reduce(join)
            .context("empty cluster")?;
        inside[homes.first().copied().unwrap_or(blocks.len())].push(Item {
            at: main.map_or(area[0], |i| refs[*i].as_ref().unwrap().1),
            kids: members.iter().map(|i| kids[*i]).collect(),
            area,
        });
    }
    if inside[blocks.len()].is_empty() {
        inside.pop();
    } else {
        blocks.push(Group {
            title: "Other parts".into(),
            parts: vec![],
        });
    }
    let mut keep = inside.iter().map(|v| !v.is_empty());
    blocks.retain(|_| keep.next().unwrap_or(false));
    inside.retain(|v| !v.is_empty());
    ensure!(!inside.is_empty(), "the sheet has no parts");
    let size = |([w, h], g): ([f64; 2], &Group)| {
        [
            up(w.max(title_width(&g.title)) + 2. * SIDE),
            up(h + TOP + SIDE),
        ]
    };
    let options = SHORT.map(|short| -> Vec<_> {
        inside
            .iter()
            .zip(&blocks)
            .map(|(items, g)| {
                let (place, need) = rows(items, short);
                (place, need, size((need, g)))
            })
            .collect()
    });
    // Blocks of about one height fill a sheet best, so try the shape that takes the
    // least paper for each block up to a few heights.
    let shapes: Vec<Vec<_>> = CAPS
        .iter()
        .map(|cap| {
            (0..inside.len())
                .map(|b| {
                    let paper = |[w, h]: [f64; 2]| ((h - cap).max(0.), (w + BLOCKS) * (h + BLOCKS));
                    let best = options.iter().min_by(|x, y| {
                        let (a, b) = (paper(x[b].2), paper(y[b].2));
                        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
                    });
                    best.expect("options")[b].clone()
                })
                .collect()
        })
        .collect();
    let (name, paper, frames, laid) = page::SHEETS
        .iter()
        .find_map(|(name, size)| {
            shapes.iter().find_map(|laid| {
                let sizes: Vec<_> = laid.iter().map(|l| l.2).collect();
                Some((*name, *size, pack(&sizes, *size)?, laid))
            })
        })
        .context("the blocks do not fit on an A0 sheet. Split the design into several sheets")?;
    let mut extra = format!(
        "\n (text {quoted_title} (exclude_from_sim no) (at {} 0) (effects (font (size {HEAD_SIZE} {HEAD_SIZE}) (color 0 0 194 1))) (uuid \"{}\"))",
        point(nm([near(paper[0] / 2.), EDGE + HEAD_SIZE / 2.]))?,
        uuid()?
    );
    for (((items, (place, [w, h], _)), g), frame) in
        inside.iter().zip(laid).zip(&blocks).zip(&frames)
    {
        let [lo, hi] = *frame;
        let corner = [
            lo[0] + (hi[0] - lo[0] - w) / 2.,
            lo[1] + TOP + (hi[1] - lo[1] - TOP - SIDE - h) / 2.,
        ];
        for (item, to) in items.iter().zip(place) {
            // Whole steps, so that pins stay on the grid.
            let by = [0, 1].map(|i| near(corner[i] + to[i] - item.area[0][i]));
            for k in &item.kids {
                page::shift(&n.kids[*k], nm(by), &mut patches)?;
            }
        }
        extra.push_str(&drawn_frame(&g.title, *frame, uuid)?);
    }
    if let Some(p) = n.all("paper").next() {
        patches.push((p.r.clone(), format!("(paper \"{name}\")")));
    }
    let end = n.r.end - 1;
    patches.push((end..end, extra));
    apply(s, patches)
}
fn is_head(k: &Node, title: &str) -> bool {
    k.kids.get(1).is_some_and(|t| t.s == title) && style(k).1 == HEAD_SIZE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(lib: &str, name: &str, value: &str, x: i64, y: i64) -> SymbolEdit {
        serde_json::from_value(json!({"lib":format!("CircuitForge:{lib}"),"reference":name,"value":value,"xy":[x * 1_270_000, y * 1_270_000],"angle":90})).unwrap()
    }
    fn ids() -> impl FnMut() -> Result<String> {
        let mut k = 0;
        move || {
            k += 1;
            Ok(format!("00000000-0000-4000-8000-{k:012}"))
        }
    }
    /// Two blocks dropped on one another, with nets joined by labels only.
    fn sheet() -> SheetEdit {
        let mut op = SheetEdit {
            file: "Blank.kicad_sch".into(),
            arrange: Some(true),
            ..Default::default()
        };
        for i in 0..3 {
            op.symbols.push(part(
                "Capacitor",
                &format!("C{}", i + 1),
                "100nF",
                40 + 10 * i,
                40,
            ));
            op.symbols.push(part(
                "Resistor",
                &format!("R{}", i + 1),
                "10k",
                42 + 10 * i,
                56,
            ));
        }
        let mut label = |pin: String, text: &str| {
            op.labels.push(PinLabel {
                pin,
                text: text.into(),
            })
        };
        for i in 1..4 {
            label(format!("C{i}.1"), "SUPPLY_IN");
            label(format!("C{i}.2"), "RETURN");
            label(format!("R{i}.1"), "SUPPLY_IN");
            label(format!("R{i}.2"), &format!("SIGNAL_{i}"));
        }
        op.groups = ["C", "R"]
            .map(|k| Group {
                title: format!("Block {k}"),
                parts: (1..4).map(|i| format!("{k}{i}")).collect(),
            })
            .into();
        op
    }
    #[test]
    fn blocks_line_up_without_overlaps() -> Result<()> {
        let blank = include_str!("../../../../samples/Blank/Blank.kicad_sch");
        let text = edit(blank, &sheet(), "Demo", true, ids())?;
        let everything = parts_of(&text)?;
        assert!(crowded(&text, &everything)?.is_empty());
        assert!(crowded_text(&text, &everything)?.is_empty(), "{text}");
        let n = root(&text)?;
        let frames: Vec<_> = n
            .all("rectangle")
            .map(|r| [xy(r, "start"), xy(r, "end")])
            .collect();
        assert_eq!(frames.len(), 2);
        assert_eq!(
            (frames[0][0][1], frames[0][1][1]),
            (frames[1][0][1], frames[1][1][1])
        );
        assert!(frames[0][1][0] < frames[1][0][0], "side by side");
        // The capacitors share one wire above and one below, with one flag each.
        let flags = |name: &str| n.all("global_label").filter(|l| l.arg(1) == name).count();
        assert_eq!(
            (flags("RETURN"), flags("SIGNAL_1"), flags("SUPPLY_IN")),
            (1, 1, 2)
        );
        assert!(n.all("label").next().is_none());
        for v in n.all("symbol") {
            for p in xy(v, "at") {
                assert!(
                    (p / GRID - (p / GRID).round()).abs() < 1e-6,
                    "{p} is off the grid"
                );
            }
        }
        // Again on the saved sheet: the same picture. A label added to it joins the flag.
        let mut again = SheetEdit {
            arrange: Some(true),
            ..Default::default()
        };
        again.symbols.push(part("Resistor", "R9", "1k", 10, 10));
        again.labels.push(PinLabel {
            pin: "R9.1".into(),
            text: "RETURN".into(),
        });
        again.groups.push(Group {
            title: "Block R".into(),
            parts: ["R1", "R2", "R3", "R9"].map(String::from).into(),
        });
        let mut k = 500;
        let more = edit(&text, &again, "Demo", true, || {
            k += 1;
            Ok(format!("00000000-0000-4000-8000-{k:012}"))
        })?;
        let n = root(&more)?;
        assert_eq!(n.all("rectangle").count(), 2);
        assert_eq!(
            n.all("global_label")
                .filter(|l| l.arg(1) == "RETURN")
                .count(),
            2
        );
        assert!(crowded_text(&more, &parts_of(&more)?)?.is_empty());
        Ok(())
    }
    #[test]
    fn a_drawing_is_never_lost() -> Result<()> {
        let blank = include_str!("../../../../samples/Blank/Blank.kicad_sch");
        let text = edit(blank, &sheet(), "Demo", true, ids())?;
        let end = text.rfind(')').unwrap();
        let noted = format!("{}(text \"Note\" (at 20 20 0) (uuid \"n\")))", &text[..end]);
        let op = SheetEdit {
            arrange: Some(true),
            ..Default::default()
        };
        let why = edit(&noted, &op, "Demo", true, ids()).unwrap_err();
        assert!(why.to_string().contains("belongs to no block"), "{why}");
        Ok(())
    }
}
