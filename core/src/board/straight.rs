//! Tracks that climb in tiny steps, as a path finder on a grid leaves them, become
//! plain straight and 45 degree pieces. The ends, vias and branches stay where they
//! are. A new piece keeps the required distance to everything else, or at least the
//! distance the old steps had.
use super::*;
use crate::board::ipc::{self, Shape};
use std::collections::{BTreeMap, BTreeSet};

type Pt = [i64; 2];
type Mm = [f64; 2];

/// Distances in mm that the board asks for.
#[derive(Clone, Copy, Debug)]
pub struct Gaps {
    pub copper: f64,
    pub edge: f64,
    pub hole: f64,
}
/// Fewer zigzags than this are normal corners.
const ZIGZAGS: usize = 3;
/// More points than this are worked on in parts.
const MOST: usize = 240;
/// Above the required distance, against rounding.
const SPARE: f64 = 0.001;

#[derive(Clone)]
struct Seg<'a> {
    id: &'a str,
    net: &'a str,
    layer: &'a str,
    width: i64,
    ends: [Pt; 2],
    free: bool,
}
struct Thing<'a> {
    shape: Shape<'a>,
    need: f64,
    /// The track this is, when it is one.
    seg: Option<&'a str>,
}
fn mm(p: Pt) -> Mm {
    p.map(|v| v as f64 / 1e6)
}
fn minus(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: Pt, b: Pt) -> i128 {
    i128::from(a[0]) * i128::from(b[0]) + i128::from(a[1]) * i128::from(b[1])
}
fn cross(a: Pt, b: Pt) -> i128 {
    i128::from(a[0]) * i128::from(b[1]) - i128::from(a[1]) * i128::from(b[0])
}
fn long(a: Pt) -> f64 {
    (a[0] as f64).hypot(a[1] as f64)
}

fn segments<'a>(b: &Node<'a>, only: Option<&BTreeSet<String>>) -> Result<Vec<Seg<'a>>> {
    let fixed = copper::fixed_ids(b);
    b.all("segment")
        .map(|t| {
            let at = |k: &str| pos(t.all(k).next().context("track without an end")?);
            let id = t.field("uuid");
            Ok(Seg {
                id,
                net: zone::net_name(b, t),
                layer: t.field("layer"),
                width: (t.field("width").parse::<f64>()? * 1e6).round() as i64,
                ends: [at("start")?, at("end")?],
                free: !id.is_empty() && !fixed.contains(id) && only.is_none_or(|o| o.contains(id)),
            })
        })
        .collect()
}
/// A chain of tracks without a branch: its tracks in order and one point more.
struct Chain {
    segs: Vec<usize>,
    points: Vec<Pt>,
}
fn chains(segs: &[Seg], pins: &[Shape]) -> Vec<Chain> {
    let mut at: BTreeMap<(&str, &str, Pt), Vec<usize>> = BTreeMap::new();
    for (i, s) in segs.iter().enumerate() {
        for p in s.ends {
            at.entry((s.net, s.layer, p)).or_default().push(i);
        }
    }
    // Only the middle of a via or pad holds a track. Steps beside it may move as
    // long as they still run over it, see `fits`.
    let on_pin = |s: &Seg, p: Pt| {
        pins.iter().any(|q| {
            q.net == s.net
                && q.layer.is_none_or(|l| l == s.layer)
                && (0..2).all(|i| ((q.lo[i] + q.hi[i]) / 2. - mm(p)[i]).abs() < 2e-6)
        })
    };
    // The next track at a point where nothing else meets.
    let next = |i: usize, p: Pt| -> Option<usize> {
        let s = &segs[i];
        let all = &at[&(s.net, s.layer, p)];
        let j = *all.iter().find(|j| **j != i)?;
        (all.len() == 2 && segs[j].free && segs[j].width == s.width && !on_pin(s, p)).then_some(j)
    };
    let mut seen = vec![false; segs.len()];
    let mut out = vec![];
    for i in 0..segs.len() {
        if seen[i] || !segs[i].free || segs[i].ends[0] == segs[i].ends[1] {
            continue;
        }
        seen[i] = true;
        let mut list = std::collections::VecDeque::from([i]);
        let mut points = std::collections::VecDeque::from(segs[i].ends);
        for front in [true, false] {
            let (mut now, mut p) = (i, segs[i].ends[usize::from(!front)]);
            while let Some(j) = next(now, p).filter(|j| !seen[*j]) {
                seen[j] = true;
                let [a, b] = segs[j].ends;
                p = if a == p { b } else { a };
                now = j;
                if front {
                    list.push_front(j);
                    points.push_front(p);
                } else {
                    list.push_back(j);
                    points.push_back(p);
                }
            }
        }
        out.push(Chain {
            segs: list.into(),
            points: points.into(),
        });
    }
    out
}
/// Stretches of a chain that zigzag in short pieces, as ranges of its tracks.
/// A curve made of short pieces turns to one side only and is left alone.
fn stepped(points: &[Pt], width: i64) -> Vec<Range<usize>> {
    let short = (1.5 * width as f64).max(300_000.);
    let dirs: Vec<Pt> = points.windows(2).map(|w| minus(w[1], w[0])).collect();
    let mut out = vec![];
    let mut from = 0;
    while from < dirs.len() {
        let mut to = from;
        while to < dirs.len() && long(dirs[to]) <= short {
            to += 1;
        }
        // The corners to the longer tracks at both ends count as well.
        let turns: Vec<i128> = dirs[from.saturating_sub(1)..(to + 1).min(dirs.len())]
            .windows(2)
            .map(|w| cross(w[0], w[1]).signum())
            .filter(|t| *t != 0)
            .collect();
        if to > from + 2 && turns.windows(2).filter(|w| w[0] != w[1]).count() >= ZIGZAGS {
            out.push(from..to);
        }
        from = to.max(from) + 1;
    }
    out
}

/// Lines, rectangles, circles, polygons and arcs on a layer.
fn drawn(n: &Node, place: &dyn Fn(Pt) -> Pt) -> Option<(Vec<Mm>, bool, f64)> {
    let get = |k: &str| pos(n.all(k).next()?).ok();
    let line = n
        .all("stroke")
        .next()
        .map_or_else(|| n.field("width"), |s| s.field("width"));
    let r = line.parse::<f64>().unwrap_or(0.) / 2.;
    let kind = n.tag().split_once('_')?.1;
    let (points, closed, r) = match kind {
        "line" => (vec![get("start")?, get("end")?], false, r),
        "rect" => {
            let ([a, b], [c, d]) = (get("start")?, get("end")?);
            (vec![[a, b], [c, b], [c, d], [a, d]], true, r)
        }
        "circle" => {
            let c = get("center")?;
            (vec![c], false, r + long(minus(get("end")?, c)) / 1e6)
        }
        "arc" => {
            let [a, m, b] = ["start", "mid", "end"].map(get);
            (outline::arc(a?, m?, b?).ok()?, false, r)
        }
        "poly" => {
            let p = n.all("pts").next()?;
            let all: Result<Vec<Pt>> = p.all("xy").map(pos).collect();
            (all.ok().filter(|p| p.len() > 2)?, true, r)
        }
        _ => return None,
    };
    Some((
        points.into_iter().map(|p| mm(place(p))).collect(),
        closed,
        r,
    ))
}
/// Everything a track has to keep away from or may be joined to.
fn things<'a>(b: &Node<'a>, gaps: Gaps) -> Result<Vec<Thing<'a>>> {
    let cu = |l: &str| l.ends_with(".Cu");
    let mut need = gaps.copper;
    for f in b.all("footprint") {
        for n in f.all("pad").chain(std::iter::once(f)) {
            need = need.max(n.field("clearance").parse().unwrap_or(0.));
        }
    }
    let mut out: Vec<Thing> = ipc::copper(b)?
        .into_iter()
        .map(|shape| Thing {
            seg: None,
            shape,
            need,
        })
        .collect();
    let mut add = |net: &'a str, layer: Option<&'a str>, (points, closed, r), need: f64| {
        out.push(Thing {
            shape: Shape::new(net, layer, points, closed, r),
            need,
            seg: None,
        });
    };
    for g in b.kids.iter().filter(|g| g.tag().starts_with("gr_")) {
        let layer = g.field("layer");
        if cu(layer)
            && let Some(d) = drawn(g, &|p| p)
        {
            add(zone::net_name(b, g), Some(layer), d, need);
        }
    }
    for f in b.all("footprint") {
        let pose = f.all("at").next().context("missing footprint pose")?;
        let (at, angle) = (pos(pose)?, degrees(pose)?);
        let place = |p: Pt| {
            let [x, y] = turned(p, angle);
            [at[0] + x, at[1] + y]
        };
        for g in f.kids.iter().filter(|g| g.tag().starts_with("fp_")) {
            let layer = g.field("layer");
            if cu(layer)
                && let Some(d) = drawn(g, &place)
            {
                add("", Some(layer), d, need);
            }
        }
        for p in f.all("pad") {
            let Some(own) = p.all("at").next() else {
                continue;
            };
            let (c, turn) = (pos(own)?, degrees(own)?);
            if p.arg(2) == "np_thru_hole" {
                let size = pos(p.all("size").next().context("hole without a size")?)?;
                let r = size[0].max(size[1]) as f64 / 2e6;
                add(
                    "",
                    None,
                    (vec![mm(place(c))], false, r),
                    need.max(gaps.hole),
                );
            }
            // The copper of a custom pad is drawn around its anchor.
            for g in p.all("primitives").flat_map(|g| &g.kids) {
                let at_pad = |q: Pt| {
                    let ([x, y], [u, v]) = (place(c), turned(q, turn));
                    [x + u, y + v]
                };
                if let Some(d) = drawn(g, &at_pad) {
                    let layer = (p.arg(2) == "smd").then(|| f.field("layer"));
                    add(zone::net_name(b, p), layer, d, need);
                }
            }
        }
    }
    for line in outline::loops(b)? {
        let mut points: Vec<Mm> = line.into_iter().map(mm).collect();
        points.extend(points.first().copied());
        add("", None, (points, false, 0.), gaps.edge);
    }
    let inner = b.all("footprint").flat_map(|f| f.all("zone"));
    for z in b.all("zone").chain(inner) {
        let Some(k) = z.all("keepout").next() else {
            continue;
        };
        if k.field("tracks") == "allowed" {
            continue;
        }
        for p in z.all("polygon") {
            let points = zone::polygon(p);
            if points.len() > 2 {
                // On every layer, which is safe for an area on a single one.
                add("", None, (points, true, 0.), SPARE);
            }
        }
    }
    Ok(out)
}

/// The straight piece between two points, or the two ways with one 45 degree bend.
fn ways(a: Pt, b: Pt) -> Vec<Vec<Pt>> {
    let [dx, dy] = minus(b, a);
    let d = dx.abs().min(dy.abs());
    if d == 0 || dx.abs() == dy.abs() {
        return vec![vec![a, b]];
    }
    let [u, v] = [d * dx.signum(), d * dy.signum()];
    vec![
        vec![a, [a[0] + u, a[1] + v], b],
        vec![a, [b[0] - u, b[1] - v], b],
    ]
}
struct Step {
    cost: f64,
    /// Direction in which the path arrives.
    dir: Option<Pt>,
    from: (usize, usize),
    way: Vec<Pt>,
}
/// The path with the fewest pieces through some of the points, or None when the
/// steps are all needed. `before` and `after` are the directions at the ends.
fn plain(
    points: &[Pt],
    [before, after]: [Option<Pt>; 2],
    fits: &dyn Fn(&[Pt], &[Pt]) -> bool,
) -> Option<Vec<Pt>> {
    let n = points.len();
    let mut best: Vec<Vec<Step>> = (0..n).map(|_| vec![]).collect();
    best[0].push(Step {
        cost: 0.,
        dir: before,
        from: (0, 0),
        way: vec![],
    });
    let soft = |a: Option<Pt>, b: Pt| a.is_none_or(|a| dot(a, b) > 0);
    for i in 0..n - 1 {
        for j in i + 1..n {
            let mut all = ways(points[i], points[j]);
            let old = [points[i], points[j]];
            if j == i + 1 && !all.contains(&old.to_vec()) {
                all.push(old.to_vec());
            }
            for way in all {
                let first = minus(way[1], way[0]);
                let last = minus(way[way.len() - 1], way[way.len() - 2]);
                // The old track itself always fits, also at a sharp corner.
                let kept = j == i + 1 && way.len() == 2;
                let Some((k, cost)) = best[i]
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| kept || soft(s.dir, first))
                    .filter(|_| kept || j < n - 1 || soft(after, last))
                    .map(|(k, s)| {
                        let straight = s.dir.is_some_and(|d| cross(d, first) == 0);
                        let pieces = way.len() - 1 - usize::from(straight);
                        (k, s.cost + pieces as f64)
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                else {
                    continue;
                };
                let length: f64 = way.windows(2).map(|w| long(minus(w[1], w[0]))).sum();
                let cost = cost + length / 1e10;
                let same = best[j].iter().position(|s| {
                    s.dir
                        .is_some_and(|d| cross(d, last) == 0 && dot(d, last) > 0)
                });
                if same.is_some_and(|s| best[j][s].cost <= cost)
                    || !kept && !fits(&points[i..=j], &way)
                {
                    continue;
                }
                let step = Step {
                    cost,
                    dir: Some(last),
                    from: (i, k),
                    way,
                };
                match same {
                    Some(s) => best[j][s] = step,
                    None => best[j].push(step),
                }
            }
        }
    }
    let end = (0..best[n - 1].len())
        .min_by(|a, b| best[n - 1][*a].cost.total_cmp(&best[n - 1][*b].cost))?;
    let mut out = vec![points[n - 1]];
    let mut now = (n - 1, end);
    while now.0 > 0 {
        let s = &best[now.0][now.1];
        out.extend(s.way.iter().rev().skip(1));
        now = s.from;
    }
    out.reverse();
    let mut k = 1;
    while k + 1 < out.len() {
        let (a, b) = (minus(out[k], out[k - 1]), minus(out[k + 1], out[k]));
        if cross(a, b) == 0 && dot(a, b) > 0 {
            out.remove(k);
        } else {
            k += 1;
        }
    }
    (out.len() < n).then_some(out)
}

/// The IDs of all straight tracks.
pub fn track_ids(text: &str) -> Result<BTreeSet<String>> {
    let b = root(text)?;
    Ok(b.all("segment")
        .map(|t| t.field("uuid").to_owned())
        .collect())
}
/// Every stretch of steps with its net and a place on it.
pub fn stepped_tracks(text: &str) -> Result<Vec<(String, Pt)>> {
    let b = root(text)?;
    let segs = segments(&b, None)?;
    Ok(chains(&segs, &[])
        .iter()
        .flat_map(|c| {
            let s = &segs[c.segs[0]];
            stepped(&c.points, s.width)
                .into_iter()
                .map(move |r| (s.net.to_owned(), c.points[(r.start + r.end) / 2]))
        })
        .collect())
}
/// A note for the review, one for the whole board.
pub fn step_review(text: &str) -> Result<Vec<Value>> {
    let all = stepped_tracks(text)?;
    let Some((net, at)) = all.first() else {
        return Ok(vec![]);
    };
    let nets: BTreeSet<&str> = all.iter().map(|s| s.0.as_str()).collect();
    let names: Vec<&str> = nets.iter().take(6).copied().collect();
    let more = if nets.len() > names.len() {
        " and others"
    } else {
        ""
    };
    Ok(vec![
        json!({"kind":"stepped_track","net":net,"xy_nm":at,"count":all.len(),
        "message":format!("{} stretch(es) of track climb in tiny steps, on {}{more}. They connect, but are hard to edit. Straighten tracks (cf_draft with straighten:true) makes them plain where there is room.", all.len(), names.join(", "))}),
    ])
}

/// One pass over the board. Returns the edit and how many pieces it replaces by how many.
fn pass(
    b: &Node,
    only: Option<&BTreeSet<String>>,
    gaps: Gaps,
) -> Result<(CopperEdit, BTreeSet<String>, [usize; 3])> {
    let segs = segments(b, only)?;
    let pins: Vec<Shape> = ipc::copper(b)?
        .into_iter()
        .filter(|s| s.pad || s.layer.is_none())
        .collect();
    let found = chains(&segs, &pins);
    let mut edit = CopperEdit::default();
    let (mut nets, mut count) = (BTreeSet::new(), [0; 3]);
    let marked = |c: &Chain| stepped(&c.points, segs[c.segs[0]].width);
    if found.iter().all(|c| marked(c).is_empty()) {
        return Ok((edit, nets, count));
    }
    let mut things = things(b, gaps)?;
    // `ipc::copper` lists the straight tracks first and in the same order.
    for (t, s) in things.iter_mut().zip(&segs) {
        t.seg = Some(s.id);
    }
    for c in &found {
        // Each stretch takes the tracks beside it along, so that it can meet them well.
        let mut parts: Vec<Range<usize>> = vec![];
        for r in marked(c) {
            let r = r.start.saturating_sub(1)..(r.end + 1).min(c.segs.len());
            match parts.last_mut() {
                Some(last) if r.start <= last.end => last.end = r.end,
                _ => parts.push(r),
            }
        }
        let parts = parts.into_iter().flat_map(|r| {
            let cuts = r.clone().step_by(MOST);
            cuts.map(move |from| from..(from + MOST).min(r.end))
        });
        for r in parts {
            let s = &segs[c.segs[r.start]];
            let points = &c.points[r.start..=r.end];
            let mine: BTreeSet<&str> = c.segs[r.clone()].iter().map(|i| segs[*i].id).collect();
            let half = s.width as f64 / 2e6;
            let line = |p: &[Pt], r: f64| {
                let p = p.iter().copied().map(mm).collect();
                Shape::new(s.net, Some(s.layer), p, false, r)
            };
            let whole = line(points, half);
            let near: Vec<&Thing> = things
                .iter()
                .filter(|t| {
                    t.shape.layer.is_none_or(|l| l == s.layer)
                        && t.seg.is_none_or(|id| !mine.contains(id))
                        && t.shape.close(&whole, t.need + SPARE)
                })
                .collect();
            let fits = |old: &[Pt], new: &[Pt]| {
                let (was, now) = (line(old, half), line(new, half));
                near.iter().all(|t| {
                    if !s.net.is_empty() && t.shape.net == s.net {
                        // What the steps touched on the way stays joined as well.
                        let (was, now) = (line(old, 0.), line(new, 0.));
                        let gap = t.shape.apart(&was);
                        return gap > half || t.shape.apart(&now) <= gap + 1e-6;
                    }
                    if !t.shape.close(&now, t.need + SPARE) {
                        return true;
                    }
                    let gap = t.shape.apart(&now);
                    gap >= t.need + SPARE || gap + 1e-6 >= t.shape.apart(&was)
                })
            };
            let dir = |k: usize| minus(c.points[k + 1], c.points[k]);
            let before = r.start.checked_sub(1).map(dir);
            let after = (r.end < c.segs.len()).then(|| dir(r.end));
            let Some(new) = plain(points, [before, after], &fits) else {
                continue;
            };
            count[0] += 1;
            count[1] += r.len();
            count[2] += new.len() - 1;
            nets.insert(s.net.to_owned());
            let mut ids = c.segs[r.clone()].iter().map(|i| segs[*i].id);
            things.retain(|t| t.seg.is_none_or(|id| !mine.contains(id)));
            for (w, id) in new.windows(2).zip(ids.by_ref()) {
                things.push(Thing {
                    shape: Shape::new(
                        s.net,
                        Some(s.layer),
                        w.iter().copied().map(mm).collect(),
                        false,
                        half,
                    ),
                    need: gaps.copper,
                    seg: Some(id),
                });
                edit.tracks.push(TrackEdit {
                    id: Some(id.to_owned()),
                    points: Some([w[0], w[1]]),
                    ..Default::default()
                });
            }
            edit.remove.extend(ids.map(str::to_owned));
        }
    }
    Ok((edit, nets, count))
}
/// Make stepped tracks plain: all of them, or only those with an ID in `only`.
/// Returns the board and what was done, Null when there was nothing to do.
pub fn straighten(
    text: &str,
    only: Option<&BTreeSet<String>>,
    gaps: Gaps,
) -> Result<(String, Value)> {
    let mut text = text.to_owned();
    let (mut nets, mut total) = (BTreeSet::new(), [0; 3]);
    // Room that one track leaves can help another one.
    for _ in 0..3 {
        let (edit, more, count) = pass(&root(&text)?, only, gaps)?;
        if edit.is_empty() {
            break;
        }
        nets.extend(more);
        total = [0, 1, 2].map(|i| total[i] + count[i]);
        let (mut tracks, mut remove) = (edit.tracks.into_iter(), edit.remove.into_iter());
        loop {
            let part = CopperEdit {
                tracks: tracks.by_ref().take(1000).collect(),
                ..Default::default()
            };
            if part.is_empty() {
                break;
            }
            text = edit_copper(&text, &part, || anyhow::bail!("no new tracks"))?;
        }
        loop {
            let part = CopperEdit {
                remove: remove.by_ref().take(1000).collect(),
                ..Default::default()
            };
            if part.is_empty() {
                break;
            }
            text = edit_copper(&text, &part, || anyhow::bail!("no new tracks"))?;
        }
    }
    if total[0] == 0 {
        return Ok((text, Value::Null));
    }
    let left = stepped_tracks(&text)?.len();
    let report = json!({"stretches":total[0],"pieces_before":total[1],"pieces_after":total[2],"nets":nets,"left":left});
    Ok((text, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    const GAPS: Gaps = Gaps {
        copper: 0.2,
        edge: 0.5,
        hole: 0.25,
    };
    fn track(id: usize, net: &str, a: Mm, b: Mm) -> String {
        format!(
            r#"(segment (start {} {}) (end {} {}) (width 0.2) (layer "F.Cu") (net "{net}") (uuid "s{id}"))"#,
            a[0], a[1], b[0], b[1]
        )
    }
    /// From (10, 10) in steps of 0.05 mm: right, then right and down.
    fn steps(n: usize) -> (Vec<Mm>, String) {
        let mut p = [10., 10.];
        let mut points = vec![p];
        for i in 0..n {
            p = [p[0] + 0.05, p[1] + if i % 2 == 1 { 0.05 } else { 0. }];
            points.push(p.map(|v| (v * 1e6_f64).round() / 1e6));
        }
        let text = points
            .windows(2)
            .enumerate()
            .map(|(i, w)| track(i, "A", w[0], w[1]))
            .collect();
        (points, text)
    }
    fn board(more: &str) -> String {
        format!(
            r#"(kicad_pcb (version 20260206) (layers (0 "F.Cu" signal) (2 "B.Cu" signal)) (gr_rect (start 0 0) (end 40 40) (layer "Edge.Cuts") (uuid "e")) {more})"#
        )
    }
    fn via(net: &str, x: f64, y: f64) -> String {
        format!(
            r#"(via (at {x} {y}) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net "{net}") (uuid "v{x}"))"#
        )
    }
    fn count(text: &str) -> usize {
        text.matches("(segment").count()
    }
    fn nearest(text: &str, net: &str) -> f64 {
        let b = root(text).unwrap();
        let all = ipc::copper(&b).unwrap();
        let (a, other): (Vec<_>, Vec<_>) = all.iter().partition(|s| s.net == net);
        a.iter()
            .flat_map(|a| other.iter().map(|o| a.apart(o)))
            .fold(f64::MAX, f64::min)
    }
    #[test]
    fn steps_become_two_pieces_with_the_same_ends() -> Result<()> {
        let (points, text) = steps(40);
        let (made, report) = straighten(&board(&text), None, GAPS)?;
        assert_eq!(count(&made), 2, "{made}");
        assert_eq!(
            (&report["pieces_before"], &report["left"]),
            (&json!(40), &json!(0))
        );
        let n = root(&made)?;
        let ends: Vec<Pt> = segments(&n, None)?.iter().flat_map(|s| s.ends).collect();
        for p in [points[0], points[40]] {
            let p = p.map(|v| (v * 1e6).round() as i64);
            assert!(ends.contains(&p), "{p:?} {ends:?}");
        }
        // A second run has nothing left to do.
        assert_eq!(straighten(&made, None, GAPS)?, (made.clone(), Value::Null));
        Ok(())
    }
    #[test]
    fn keeps_clear_of_other_copper() -> Result<()> {
        // One via on each side, just far enough from the steps. Plain ways cut a corner.
        let (_, text) = steps(80);
        for (x, y) in [(11.7, 11.55), (12.5, 10.55), (11.2, 10.95), (13.2, 11.0)] {
            let text = board(&(text.clone() + &via("B", x, y)));
            let before = nearest(&text, "A");
            let (made, _) = straighten(&text, None, GAPS)?;
            assert!(count(&made) < 80, "{x} {y}");
            assert!(nearest(&made, "A") + 1e-6 >= before.min(0.2), "{x} {y}");
        }
        Ok(())
    }
    #[test]
    fn two_tracks_do_not_move_into_each_other() -> Result<()> {
        let (points, text) = steps(60);
        let other: String = points
            .windows(2)
            .enumerate()
            .map(|(i, w)| {
                track(
                    100 + i,
                    "B",
                    [w[0][0], w[0][1] + 0.45],
                    [w[1][0], w[1][1] + 0.45],
                )
            })
            .collect();
        let text = board(&(text + &other));
        let before = nearest(&text, "A");
        let (made, _) = straighten(&text, None, GAPS)?;
        assert!(count(&made) < 30, "{}", count(&made));
        assert!(nearest(&made, "A") + 1e-6 >= before.min(0.2));
        Ok(())
    }
    #[test]
    fn a_branch_a_via_and_a_keepout_are_respected() -> Result<()> {
        let (points, text) = steps(40);
        // The branch starts in the middle, and a via sits on a later corner.
        let (mid, hole) = (points[20], points[30]);
        let text =
            text + &track(200, "A", mid, [mid[0], mid[1] + 3.]) + &via("A", hole[0], hole[1]);
        let (made, _) = straighten(&board(&text), None, GAPS)?;
        assert!(count(&made) <= 7, "{made}");
        let n = root(&made)?;
        let ends: Vec<Pt> = segments(&n, None)?.iter().flat_map(|s| s.ends).collect();
        for p in [mid, hole] {
            let p = p.map(|v| (v * 1e6).round() as i64);
            assert!(ends.iter().filter(|e| **e == p).count() >= 2);
        }
        // A keepout over every plain way.
        let (_, text) = steps(40);
        let area = r#"(zone (layer "F.Cu") (uuid "k") (keepout (tracks not_allowed)) (polygon (pts (xy 11.1 9) (xy 12 9) (xy 12 10.4) (xy 11.1 10.4))))"#;
        let text = board(&(text + area));
        let b = root(&text)?;
        let gap = |t: &str| -> Result<f64> {
            let (b, n) = (&b, root(t)?);
            let area = Shape::new(
                "",
                None,
                zone::polygon(b.all("zone").next().unwrap().all("polygon").next().unwrap()),
                true,
                0.,
            );
            Ok(ipc::copper(&n)?
                .iter()
                .map(|s| s.apart(&area))
                .fold(f64::MAX, f64::min))
        };
        let (made, _) = straighten(&text, None, GAPS)?;
        assert!(gap(&made)? > 0. || gap(&text)? == 0.);
        Ok(())
    }
    #[test]
    fn leaves_locked_tracks_curves_and_old_tracks_alone() -> Result<()> {
        let (_, text) = steps(40);
        let locked = board(&text.replace("(width", "(locked yes) (width"));
        assert_eq!(straighten(&locked, None, GAPS)?.1, Value::Null);
        // Only new tracks.
        let new = BTreeSet::from(["other".to_owned()]);
        assert_eq!(straighten(&board(&text), Some(&new), GAPS)?.1, Value::Null);
        // A quarter circle of short pieces turns to one side.
        let at = |i: usize| {
            let a = i as f64 * std::f64::consts::PI / 60.;
            [10. + 2. * a.sin(), 12. - 2. * a.cos()].map(|v| (v * 1e6).round() / 1e6)
        };
        let curve: String = (0..30).map(|i| track(i, "A", at(i), at(i + 1))).collect();
        assert_eq!(straighten(&board(&curve), None, GAPS)?.1, Value::Null);
        assert!(step_review(&board(&curve))?.is_empty());
        assert_eq!(step_review(&board(&text))?[0]["count"], 1);
        Ok(())
    }
}
