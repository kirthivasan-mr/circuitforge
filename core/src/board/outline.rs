//! Board outline as closed polygons. Edge.Cuts lines, arcs, rectangles,
//! circles, polygons and Bezier curves are chained into loops. The loop with
//! the largest area is the board; every other loop must be a cutout inside it.
//! Curves are tessellated with at most `CHORD` nm deviation, inscribed in the
//! true curve; callers add `CHORD` to edge clearance.
use super::*;

pub(super) const CHORD: i64 = 1000;
type Pt = [i64; 2];

fn point(n: &Node, key: &str) -> Result<Pt> {
    pos(n
        .all(key)
        .next()
        .with_context(|| format!("outline {key}"))?)
}
fn steps(radius: f64, sweep: f64) -> usize {
    let per = 2. * (1. - CHORD as f64 / radius.max(CHORD as f64 * 2.)).acos();
    ((sweep.abs() / per).ceil() as usize).clamp(1, 720)
}
fn circle_pts(c: [f64; 2], r: f64, a0: f64, sweep: f64, out: &mut Vec<Pt>) {
    let n = steps(r, sweep);
    for i in 1..=n {
        let t = a0 + sweep * i as f64 / n as f64;
        out.push([
            (c[0] + r * t.cos()).round() as i64,
            (c[1] + r * t.sin()).round() as i64,
        ]);
    }
}
/// Tessellate a three-point arc from start (exclusive) to end (inclusive).
pub(super) fn arc(a: Pt, m: Pt, b: Pt) -> Result<Vec<Pt>> {
    let f = |p: Pt| [p[0] as f64, p[1] as f64];
    let ([ax, ay], [mx, my], [bx, by]) = (f(a), f(m), f(b));
    let d = 2. * (ax * (my - by) + mx * (by - ay) + bx * (ay - my));
    if d.abs() < 1. {
        return Ok(vec![b]);
    }
    let sq = |x: f64, y: f64| x * x + y * y;
    let ux = (sq(ax, ay) * (my - by) + sq(mx, my) * (by - ay) + sq(bx, by) * (ay - my)) / d;
    let uy = (sq(ax, ay) * (bx - mx) + sq(mx, my) * (ax - bx) + sq(bx, by) * (mx - ax)) / d;
    let r = (ax - ux).hypot(ay - uy);
    ensure!(r.is_finite() && r < 1e10, "degenerate arc");
    let ang = |x: f64, y: f64| (y - uy).atan2(x - ux);
    let (t0, tm, t1) = (ang(ax, ay), ang(mx, my), ang(bx, by));
    let tau = std::f64::consts::TAU;
    let ccw = |t: f64| (t - t0).rem_euclid(tau);
    let sweep = if ccw(tm) <= ccw(t1) {
        ccw(t1)
    } else {
        ccw(t1) - tau
    };
    let mut out = vec![];
    circle_pts([ux, uy], r, t0, sweep, &mut out);
    *out.last_mut().unwrap() = b;
    Ok(out)
}
fn bezier(p: [Pt; 4]) -> Vec<Pt> {
    (1..=48)
        .map(|i| {
            let t = i as f64 / 48.;
            let w = [
                (1. - t).powi(3),
                3. * t * (1. - t).powi(2),
                3. * t * t * (1. - t),
                t.powi(3),
            ];
            [0, 1].map(|k| (0..4).map(|j| w[j] * p[j][k] as f64).sum::<f64>().round() as i64)
        })
        .collect()
}
pub(super) fn area2(p: &[Pt]) -> i128 {
    p.iter()
        .zip(p.iter().cycle().skip(1))
        .map(|(a, b)| i128::from(a[0]) * i128::from(b[1]) - i128::from(b[0]) * i128::from(a[1]))
        .sum()
}
pub(super) fn inside(p: Pt, poly: &[Pt]) -> bool {
    let mut c = false;
    for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x =
                a[0] as f64 + (p[1] - a[1]) as f64 * (b[0] - a[0]) as f64 / (b[1] - a[1]) as f64;
            if (p[0] as f64) < x {
                c = !c
            }
        }
    }
    c
}

pub(super) fn loops(b: &Node) -> Result<Vec<Vec<Pt>>> {
    let mut closed: Vec<Vec<Pt>> = vec![];
    let mut open: Vec<Vec<Pt>> = vec![];
    collect(&b.kids, "gr_", &|p| p, &mut closed, &mut open)?;
    // Connectors can carry a part of the board edge, such as a USB cutout.
    for f in b.all("footprint").filter(|f| has_outline(f)) {
        let at = f.all("at").next().context("missing footprint pose")?;
        let ([x, y], angle) = (pos(at)?, degrees(at)?);
        let place = |p: Pt| {
            let [u, v] = turned(p, angle);
            [x + u, y + v]
        };
        collect(&f.kids, "fp_", &place, &mut closed, &mut open)?;
    }
    close(closed, open)
}
/// Read Edge.Cuts drawings: whole loops and pieces still to be joined.
fn collect(
    items: &[Node],
    prefix: &str,
    place: &dyn Fn(Pt) -> Pt,
    closed: &mut Vec<Vec<Pt>>,
    open: &mut Vec<Vec<Pt>>,
) -> Result<()> {
    let point = |n: &Node, key: &str| point(n, key).map(place);
    let pos = |n: &Node| pos(n).map(place);
    for g in items.iter().filter(|g| g.field("layer") == "Edge.Cuts") {
        match g.tag().strip_prefix(prefix).unwrap_or(g.tag()) {
            "rect" => {
                // Four corners, also when the footprint is turned.
                let (a, c) = (self::point(g, "start")?, self::point(g, "end")?);
                closed.push([a, [c[0], a[1]], c, [a[0], c[1]]].map(place).to_vec());
            }
            "circle" => {
                let [c, e] = [point(g, "center")?, point(g, "end")?];
                let r = ((e[0] - c[0]) as f64).hypot((e[1] - c[1]) as f64);
                ensure!(r >= 10_000., "degenerate outline circle");
                let mut pts = vec![];
                circle_pts(
                    [c[0] as f64, c[1] as f64],
                    r,
                    0.,
                    std::f64::consts::TAU,
                    &mut pts,
                );
                pts.pop();
                closed.push(pts);
            }
            "poly" => {
                let pts = g.all("pts").next().context("outline pts")?;
                let mut v = vec![];
                for item in &pts.kids[1..] {
                    match item.tag() {
                        "xy" => v.push(pos(item)?),
                        "arc" => {
                            let [a, m, e] = ["start", "mid", "end"].map(|k| point(item, k));
                            let a = a?;
                            if v.last() != Some(&a) {
                                v.push(a)
                            }
                            v.extend(arc(a, m?, e?)?);
                        }
                        _ => anyhow::bail!("unsupported outline polygon element"),
                    }
                }
                closed.push(v);
            }
            "line" => open.push(vec![point(g, "start")?, point(g, "end")?]),
            "arc" => {
                let a = point(g, "start")?;
                let mut v = vec![a];
                v.extend(arc(a, point(g, "mid")?, point(g, "end")?)?);
                open.push(v);
            }
            "curve" => {
                let pts = g.all("pts").next().context("curve pts")?;
                let q: Vec<_> = pts.all("xy").map(pos).collect::<Result<_>>()?;
                ensure!(q.len() == 4, "invalid outline curve");
                let mut v = vec![q[0]];
                v.extend(bezier([q[0], q[1], q[2], q[3]]));
                open.push(v);
            }
            "text" | "text_box" | "dimension" => {}
            other => anyhow::bail!("unsupported Edge.Cuts item {other}"),
        }
    }
    Ok(())
}
fn close(mut closed: Vec<Vec<Pt>>, mut open: Vec<Vec<Pt>>) -> Result<Vec<Vec<Pt>>> {
    // Chain open pieces end to end. KiCad joins ends within a few nm.
    let near = |a: Pt, b: Pt| (a[0] - b[0]).abs() <= 2000 && (a[1] - b[1]).abs() <= 2000;
    while let Some(mut chain) = open.pop() {
        loop {
            if chain.len() > 2 && near(chain[0], *chain.last().unwrap()) {
                chain.pop();
                break;
            }
            let end = *chain.last().unwrap();
            let k = open
                .iter()
                .position(|p| near(p[0], end) || near(*p.last().unwrap(), end))
                .with_context(|| gap(end, chain[0], &open))?;
            let mut piece = open.swap_remove(k);
            if !near(piece[0], end) {
                piece.reverse()
            }
            chain.extend_from_slice(&piece[1..]);
        }
        closed.push(chain);
    }
    ensure!(!closed.is_empty(), "missing outline");
    ensure!(closed.len() <= 64, "too many outline loops");
    for l in &mut closed {
        l.dedup();
        ensure!(l.len() >= 3 && l.len() <= 20_000, "invalid outline loop");
        ensure!(area2(l) != 0, "zero-area outline loop");
    }
    let outer = (0..closed.len())
        .max_by_key(|&i| area2(&closed[i]).abs())
        .unwrap();
    closed.swap(0, outer);
    for (i, hole) in closed.iter().enumerate().skip(1) {
        ensure!(
            hole.iter().all(|&p| inside(p, &closed[0]))
                && !closed[1..]
                    .iter()
                    .enumerate()
                    .any(|(j, other)| j + 1 != i && inside(hole[0], other)),
            "outline cutouts must lie inside the board and not nest"
        );
    }
    Ok(closed)
}

/// Where the outline is open, with the nearest loose end to join.
fn gap(end: Pt, start: Pt, open: &[Vec<Pt>]) -> String {
    let far = |p: Pt| ((p[0] - end[0]) as f64).hypot((p[1] - end[1]) as f64) / 1e6;
    let next = open
        .iter()
        .flat_map(|p| [p[0], *p.last().unwrap()])
        .chain([start])
        .min_by(|a, b| far(*a).total_cmp(&far(*b)))
        .unwrap_or(start);
    let mm = |p: Pt| format!("{}, {} mm", p[0] as f64 / 1e6, p[1] as f64 / 1e6);
    format!(
        "open board outline: the Edge.Cuts line that ends at {} joins nothing. The nearest other end is {:.3} mm away at {}. Join them in KiCad",
        mm(end),
        far(next),
        mm(next)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chains_rounded_outline_with_cutout() {
        let s = r#"(kicad_pcb
            (gr_line (start 2 0) (end 18 0) (layer "Edge.Cuts"))
            (gr_arc (start 18 0) (mid 19.414214 0.585786) (end 20 2) (layer "Edge.Cuts"))
            (gr_line (start 20 2) (end 20 10) (layer "Edge.Cuts"))
            (gr_line (start 0 10) (end 20 10) (layer "Edge.Cuts"))
            (gr_line (start 0 10) (end 0 2) (layer "Edge.Cuts"))
            (gr_arc (start 0 2) (mid 0.585786 0.585786) (end 2 0) (layer "Edge.Cuts"))
            (gr_circle (center 10 5) (end 11 5) (layer "Edge.Cuts")))"#;
        let l = loops(&root(s).unwrap()).unwrap();
        assert_eq!(l.len(), 2);
        assert!(l[0].len() > 10 && inside([10_000_000, 1_000_000], &l[0]));
        assert!(!inside([300_000, 300_000], &l[0]));
        assert!(inside([10_000_000, 5_000_000], &l[1]));
        let broken = s.replace("(start 20 2) (end 20 10)", "(start 20 2) (end 20 9)");
        let message = loops(&root(&broken).unwrap()).unwrap_err().to_string();
        assert!(
            message.contains("1.000 mm away at 20, 10 mm")
                || message.contains("1.000 mm away at 20, 9 mm"),
            "{message}"
        );
        // The same edge with one side drawn in a turned footprint.
        let moved = s.replace(
            r#"(gr_line (start 20 2) (end 20 10) (layer "Edge.Cuts"))"#,
            r#"(footprint "Slot" (layer "F.Cu") (at 20 6 90) (fp_line (start -4 0) (end 4 0) (layer "Edge.Cuts")))"#,
        );
        assert_eq!(loops(&root(&moved).unwrap()).unwrap().len(), 2);
    }
}
