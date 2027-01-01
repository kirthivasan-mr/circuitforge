mod advice;
use super::*;
pub use advice::{noise_review, placement_advice};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub reference: String,
    pub x_nm: i64,
    pub y_nm: i64,
    pub rotation: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<String>,
}

type Point = [i64; 2];
const MM: i64 = 1_000_000;
/// [x, y] ranges parts may use: the board outline.
pub(super) type Limits = [[i64; 2]; 2];
/// Outline of the blank CircuitForge template.
pub(super) const LIMITS: Limits = [[10 * MM, 110 * MM], [10 * MM, 80 * MM]];
const SIDES: [&str; 4] = ["left", "right", "top", "bottom"];
pub(super) const GRID: i64 = 5_000;
/// Default clearance and rounding when the outline is fitted to the courtyards.
const MARGIN: i64 = 3 * MM;
const FIT_GRID: i64 = 100_000;
const EDGE_GAP: i64 = 500_000;

#[derive(Clone, Copy, Debug)]
pub(super) struct Bounds {
    lo: Point,
    hi: Point,
    /// Edge-mounted parts: the courtyard is clipped at the footprint's "PCB Edge"
    /// marker, and that side (axis, high side?) must lie on the board outline.
    edge: Option<(usize, bool)>,
    overhang: i64,
}

impl Bounds {
    fn include(&mut self, p: Point) {
        for (i, v) in p.into_iter().enumerate() {
            self.lo[i] = self.lo[i].min(v);
            self.hi[i] = self.hi[i].max(v);
        }
    }

    // Standard KiCad courtyards enclose the body and pads.
    pub(super) fn courtyard(fp: &Node) -> Result<Self> {
        let mut points = vec![];
        for g in fp.kids.iter().filter(|g| {
            g.field("layer")
                == if fp.field("layer") == "B.Cu" {
                    "B.CrtYd"
                } else {
                    "F.CrtYd"
                }
        }) {
            let get = |key: &str| pos(g.all(key).next().context("missing courtyard point")?);
            match g.tag() {
                "fp_line" | "fp_rect" => points.extend([get("start")?, get("end")?]),
                "fp_arc" => ensure!(arc_points(g, &mut points)?, "invalid courtyard arc"),
                "fp_circle" => {
                    let c = get("center")?;
                    let end = get("end")?;
                    let radius = ((c[0] - end[0]) as f64)
                        .hypot((c[1] - end[1]) as f64)
                        .ceil() as i64;
                    points.extend([c.map(|v| v - radius), c.map(|v| v + radius)]);
                }
                _ => anyhow::bail!("unsupported courtyard geometry"),
            }
        }
        let first = *points.first().context("missing front courtyard")?;
        let mut bounds = Self {
            lo: first,
            hi: first,
            edge: None,
            overhang: 0,
        };
        for p in points {
            bounds.include(p);
        }
        // KiCad connector footprints mark the board edge with a "PCB Edge" user text
        // on the edge line. The part may overhang only past that line.
        if let Some(t) = fp
            .all("fp_text")
            .find(|t| t.arg(1) == "user" && t.arg(2).eq_ignore_ascii_case("PCB Edge"))
        {
            let at = t.all("at").next().context("missing PCB Edge position")?;
            let axis = if at.arg(3).parse::<f64>().unwrap_or(0.).rem_euclid(180.) == 90. {
                0
            } else {
                1
            };
            let y = pos(at)?[axis];
            if bounds.lo[axis] <= y && y <= bounds.hi[axis] {
                if 2 * y > bounds.lo[axis] + bounds.hi[axis] {
                    bounds.overhang = bounds.hi[axis] - y;
                    bounds.hi[axis] = y;
                    bounds.edge = Some((axis, true));
                } else {
                    bounds.overhang = y - bounds.lo[axis];
                    bounds.lo[axis] = y;
                    bounds.edge = Some((axis, false));
                }
            }
        }
        ensure!(
            (0..2).all(|i| bounds.lo[i] < bounds.hi[i]),
            "missing or invalid front courtyard"
        );
        Ok(bounds)
    }

    pub(super) fn corners(self) -> [Point; 2] {
        [self.lo, self.hi]
    }
    /// The room a part that is already on the board takes, in board coordinates.
    /// Parts on the back only block their through holes. None when nothing is in the way.
    pub(super) fn occupied(fp: &Node) -> Result<Option<Self>> {
        let at = fp.all("at").next().context("missing footprint pose")?;
        let angle = degrees(at)?;
        let [x, y] = pos(at)?;
        let mut corners = vec![];
        let mut add = |lo: Point, hi: Point| {
            corners.extend([lo, hi, [lo[0], hi[1]], [hi[0], lo[1]]]);
        };
        let front = fp.field("layer") != "B.Cu";
        match Self::courtyard(fp) {
            Ok(b) if front => add(b.lo, b.hi),
            _ => {
                for pad in fp
                    .all("pad")
                    .filter(|p| front || p.arg(2).ends_with("thru_hole"))
                {
                    let size = pos(pad.all("size").next().context("missing pad size")?)?;
                    let c = pos(pad.all("at").next().context("missing pad position")?)?;
                    // Half the diagonal covers the pad at any angle.
                    let r = ((size[0] as f64).hypot(size[1] as f64) / 2.).ceil() as i64;
                    add(c.map(|v| v - r), c.map(|v| v + r));
                }
            }
        }
        let mut points = corners.into_iter().map(|p| {
            let [u, v] = turned(p, angle);
            [x + u, y + v]
        });
        let Some(first) = points.next() else {
            return Ok(None);
        };
        let mut bounds = Self {
            lo: first,
            hi: first,
            edge: None,
            overhang: 0,
        };
        points.for_each(|p| bounds.include(p));
        Ok(Some(bounds))
    }

    fn at(mut self, xy: Point, rotation: u16) -> Self {
        for _ in 0..rotation / 90 {
            // (x, y) -> (y, -x): the y axis becomes x, x becomes a negated y.
            self = Self {
                lo: [self.lo[1], -self.hi[0]],
                hi: [self.hi[1], -self.lo[0]],
                overhang: self.overhang,
                edge: self
                    .edge
                    .map(|(axis, high)| if axis == 1 { (0, high) } else { (1, !high) }),
            };
        }
        for (i, v) in xy.into_iter().enumerate() {
            self.lo[i] += v;
            self.hi[i] += v;
        }
        self
    }

    /// Whether the points of this rectangle lie in the circle inside `limits`.
    fn in_circle(self, limits: &Limits, corners: bool) -> bool {
        let r = (limits[0][1] - limits[0][0]) as f64 / 2.;
        let c = limits.map(|[lo, hi]| (lo + hi) as f64 / 2.);
        let mid = [0, 1].map(|i| (self.lo[i] + self.hi[i]) as f64 / 2.);
        let half = [0, 1].map(|i| (self.hi[i] - self.lo[i]) as f64 / 2.);
        let signs = if corners {
            [[1., 1.], [1., -1.], [-1., 1.], [-1., -1.]]
        } else {
            [[1., 0.], [-1., 0.], [0., 1.], [0., -1.]]
        };
        signs
            .iter()
            .all(|s| (mid[0] + s[0] * half[0] - c[0]).hypot(mid[1] + s[1] * half[1] - c[1]) < r)
    }
    /// Whether the rectangle lies inside the first loop and touches no other.
    fn within(self, loops: &[Vec<Point>]) -> bool {
        let Some((board, cutouts)) = loops.split_first() else {
            return true;
        };
        let crosses = |a: Point, b: Point| {
            // The part of the line from a to b that is inside the rectangle.
            let (mut from, mut to) = (0f64, 1f64);
            for i in 0..2 {
                let (p, d) = (a[i] as f64, (b[i] - a[i]) as f64);
                let (lo, hi) = (self.lo[i] as f64, self.hi[i] as f64);
                if d == 0. {
                    if p < lo || p > hi {
                        return false;
                    }
                } else {
                    let (s, e) = ((lo - p) / d, (hi - p) / d);
                    from = from.max(s.min(e));
                    to = to.min(s.max(e));
                }
            }
            from <= to
        };
        outline::inside(self.lo, board)
            && !cutouts.iter().any(|c| outline::inside(self.lo, c))
            && !loops.iter().any(|l| {
                l.iter()
                    .zip(l.iter().cycle().skip(1))
                    .any(|(a, b)| crosses(*a, *b))
            })
    }
    fn overlaps(self, other: Self) -> bool {
        (0..2).all(|i| self.lo[i] < other.hi[i] && other.lo[i] < self.hi[i])
    }
    /// How far this part has to move per axis to stop touching the other one.
    fn needed(self, other: Self) -> Point {
        [0, 1].map(|i| {
            let back = self.hi[i] - other.lo[i];
            let on = other.hi[i] - self.lo[i];
            if back < on { -back } else { on }
        })
    }
    fn shift(&mut self, by: Point) {
        for (i, v) in by.into_iter().enumerate() {
            self.lo[i] += v;
            self.hi[i] += v;
        }
    }
}

// Walk strongest connections first. Small nets outweigh shared rails.
// The sorted reference order breaks ties, including between disconnected groups.
pub(super) fn order(netlist: &Netlist) -> Result<Vec<usize>> {
    let n = netlist.components.len();
    let ids: BTreeMap<_, _> = netlist
        .components
        .iter()
        .enumerate()
        .map(|(i, c)| (c.reference.as_str(), i))
        .collect();
    ensure!(ids.len() == n, "duplicate component reference");
    let mut weights = vec![vec![0usize; n]; n];
    for signal in &netlist.signals {
        let members = signal
            .pins
            .iter()
            .map(|p| {
                ids.get(p.reference.as_str())
                    .copied()
                    .context("unknown netlist pin reference")
            })
            .collect::<Result<BTreeSet<_>>>()?;
        for &i in &members {
            for &j in &members {
                weights[i][j] += 1000 / members.len();
            }
        }
    }
    let mut remaining: BTreeSet<_> = (0..n).collect();
    let mut placed: Vec<usize> = vec![];
    while !remaining.is_empty() {
        let next = *remaining
            .iter()
            .rev()
            .max_by_key(|&&i| {
                (
                    placed.last().map_or(0, |&j| weights[i][j]),
                    placed.iter().map(|&j| weights[i][j]).sum::<usize>(),
                )
            })
            .unwrap();
        remaining.remove(&next);
        placed.push(next);
    }
    Ok(placed)
}

pub(super) fn overrides<'a>(
    netlist: &Netlist,
    placements: &'a [Placement],
    limits: &Limits,
) -> Result<BTreeMap<&'a str, &'a Placement>> {
    let mut result = BTreeMap::new();
    for p in placements {
        let r = p.reference.as_str();
        ensure!(
            netlist.components.iter().any(|c| c.reference == r),
            "unknown placement reference {r}"
        );
        ensure!(
            result.insert(r, p).is_none(),
            "duplicate placement reference {r}"
        );
        ensure!(
            matches!(p.rotation, 0 | 90 | 180 | 270),
            "invalid rotation for {r}"
        );
        ensure!(
            p.x_nm % GRID == 0 && p.y_nm % GRID == 0,
            "placement for {r} must use a {GRID} nm grid"
        );
        ensure!(
            (limits[0][0]..=limits[0][1]).contains(&p.x_nm)
                && (limits[1][0]..=limits[1][1]).contains(&p.y_nm),
            "off-board placement for {r}: the board area is x {} to {} mm and y {} to {} mm. For positions from the top left corner of the board pass origin:\"board\" to cf_layout. For a larger board pass board with width_nm and height_nm",
            limits[0][0] as f64 / 1e6,
            limits[0][1] as f64 / 1e6,
            limits[1][0] as f64 / 1e6,
            limits[1][1] as f64 / 1e6
        );
    }
    Ok(result)
}

pub(super) struct Plan<'a> {
    pub(super) edges: Vec<Value>,
    pub(super) limits: Limits,
    /// The board is the circle inside `limits`.
    pub(super) round: bool,
    /// The outline and its cutouts when it is neither a rectangle nor a circle.
    pub(super) loops: Vec<Vec<Point>>,
    defaults: Vec<Bounds>,
    /// Parts already on the board. They never move.
    pub(super) fixed: Vec<(String, Bounds)>,
    actual: Vec<(&'a str, Bounds)>,
    poses: Vec<Placement>,
    problems: Vec<String>,
    /// Parts without a free place.
    pub(super) left_out: Vec<String>,
}

impl<'a> Plan<'a> {
    pub(super) fn new(limits: Limits) -> Self {
        Self {
            edges: vec![],
            limits,
            round: false,
            loops: vec![],
            defaults: vec![],
            fixed: vec![],
            actual: vec![],
            poses: vec![],
            problems: vec![],
            left_out: vec![],
        }
    }
    /// Where the board ends on one side of a part: the same line twice on a
    /// rectangle. On a round board the first is the depth at which the part's
    /// whole edge is still on the board, the second where the edge just touches
    /// the circle. None when the part reaches past the circle sideways.
    fn rim(&self, part: Bounds, axis: usize, high: bool) -> Option<[i64; 2]> {
        let [lo, hi] = self.limits[axis];
        if !self.round {
            return Some([self.limits[axis][usize::from(high)]; 2]);
        }
        let r = (hi - lo) as f64 / 2.;
        let other = self.limits[1 - axis];
        let middle = (other[0] + other[1]) as f64 / 2.;
        let [a, b] = [part.lo[1 - axis], part.hi[1 - axis]].map(|v| v as f64 - middle);
        let far = a.abs().max(b.abs());
        let near = if a < 0. && b > 0. {
            0.
        } else {
            a.abs().min(b.abs())
        };
        // Past 45 degrees the part belongs to the neighbouring side.
        if far > r * std::f64::consts::FRAC_1_SQRT_2 {
            return None;
        }
        let c = (lo + hi) as f64 / 2.;
        let side = if high { 1. } else { -1. };
        Some([far, near].map(|v| (c + side * (r * r - v * v).sqrt()).round() as i64))
    }
    /// How far to move an edge part so that its marked side lies on the edge.
    fn to_edge(&self, part: Bounds) -> Option<i64> {
        let (axis, high) = part.edge?;
        let [deep, _] = self.rim(part, axis, high)?;
        let now = if high { part.hi[axis] } else { part.lo[axis] };
        // Round towards the middle of the board, so the edge stays on it.
        let by = deep - now;
        Some(if high {
            by.div_euclid(GRID) * GRID
        } else {
            -(-by).div_euclid(GRID) * GRID
        })
    }
    fn inside(&self, part: Bounds) -> bool {
        (0..2).all(|i| {
            [false, true].into_iter().all(|high| {
                let v = if high { part.hi[i] } else { part.lo[i] };
                if part.edge == Some((i, high)) {
                    self.rim(part, i, high)
                        .is_some_and(|[a, b]| (a.min(b) - GRID..=a.max(b) + GRID).contains(&v))
                } else if high {
                    v < self.limits[i][1]
                } else {
                    v > self.limits[i][0]
                }
            })
        })
    }
    /// Room for a part that is placed automatically, whole courtyard included and
    /// with KiCad's usual copper distance to the board edge.
    fn free(&self, part: Bounds) -> bool {
        if part.edge.is_some() {
            return self.inside(part);
        }
        let mut wide = part;
        wide.lo = wide.lo.map(|v| v - EDGE_GAP);
        wide.hi = wide.hi.map(|v| v + EDGE_GAP);
        self.inside(wide)
            && (!self.round || wide.in_circle(&self.limits, true))
            && wide.within(&self.loops)
    }
    /// A stated position. A courtyard is often round itself, such as that of a
    /// mounting hole, so only the middle of each side has to be on a round board.
    fn accepts(&self, part: Bounds) -> bool {
        self.inside(part)
            && (!self.round || part.edge.is_some() || part.in_circle(&self.limits, false))
    }
    /// Every overlap and off-board part in one message, with the distance to move.
    pub(super) fn finish(&self) -> Result<()> {
        ensure!(self.problems.is_empty(), "{}", self.problems.join("; "));
        Ok(())
    }
    /// The nearest free place along the board edge for a part that has to be on it.
    fn along_edge(&self, part: Bounds, set: &[Bounds], gap: i64) -> Option<Point> {
        let (axis, _) = part.edge?;
        let other = 1 - axis;
        let [lo, hi] = self.limits[other];
        let up = |v: i64| (v + GRID - 1).div_euclid(GRID) * GRID;
        let mut steps = vec![0];
        for b in set {
            steps.push(up(b.hi[other] + gap - part.lo[other]));
            steps.push(-up(part.hi[other] + gap - b.lo[other]));
        }
        let first = up(lo - part.lo[other]);
        steps.extend((0..=(hi - lo) / (MM / 2)).map(|i| first + i * MM / 2));
        steps.sort_by_key(|v| v.abs());
        steps.into_iter().find_map(|along| {
            let mut to = part;
            let mut by = [0; 2];
            by[other] = along;
            to.shift(by);
            by[axis] = self.to_edge(to)?;
            let mut depth = [0; 2];
            depth[axis] = by[axis];
            to.shift(depth);
            let mut wide = to;
            wide.lo = wide.lo.map(|v| v - gap + 1);
            wide.hi = wide.hi.map(|v| v + gap - 1);
            (self.free(to) && !set.iter().any(|b| wide.overlaps(*b))).then_some(by)
        })
    }
    /// Move overlapping parts to the nearest free place, keeping rotations and
    /// board-edge alignment. Parts that already fit stay where they are. The
    /// second list names the parts that fit nowhere.
    /// With room for reference text between the parts where the board allows it.
    pub(super) fn spread(&self) -> Result<(Vec<Placement>, Vec<String>)> {
        let roomy = self.spread_by(1_200_000)?;
        if roomy.1.len() == self.left_out.len() {
            return Ok(roomy);
        }
        self.spread_by(250_000)
    }
    fn spread_by(&self, gap: i64) -> Result<(Vec<Placement>, Vec<String>)> {
        let mut poses = self.poses.clone();
        let mut left_out = self.left_out.clone();
        let rects: Vec<Bounds> = self.actual.iter().map(|(_, b)| *b).collect();
        // Connectors own their edge, and large parts are the hardest to fit.
        let mut order: Vec<usize> = (0..rects.len()).collect();
        order.sort_by_key(|&i| {
            let size = |axis: usize| i128::from(rects[i].hi[axis] - rects[i].lo[axis]);
            (rects[i].edge.is_none(), -(size(0) * size(1)))
        });
        let mut set: Vec<Bounds> = self.fixed.iter().map(|(_, b)| *b).collect();
        for i in order {
            let part = rects[i];
            if self.accepts(part) && !set.iter().any(|b| part.overlaps(*b)) {
                set.push(part);
                continue;
            }
            if part.edge.is_some() {
                let Some(by) = self.along_edge(part, &set, gap) else {
                    left_out.push(poses[i].reference.clone());
                    continue;
                };
                let mut to = part;
                to.shift(by);
                set.push(to);
                poses[i].x_nm += by[0];
                poses[i].y_nm += by[1];
                continue;
            }
            // The nearest free place touches a neighbour or the board edge on
            // each axis where the part moved.
            let up =
                |v: i64| v.div_euclid(GRID) * GRID + if v.rem_euclid(GRID) == 0 { 0 } else { GRID };
            let steps = [0, 1].map(|axis| {
                let [lo, hi] = self.limits[axis];
                let mut by = vec![
                    0,
                    up(lo + EDGE_GAP + 1 - part.lo[axis]),
                    -up(part.hi[axis] + EDGE_GAP + 1 - hi),
                ];
                for b in &set {
                    by.push(up(b.hi[axis] + gap - part.lo[axis]));
                    by.push(-up(part.hi[axis] + gap - b.lo[axis]));
                }
                by.sort_by_key(|v| v.abs());
                by.dedup();
                by
            });
            let mut best: Option<(i128, Point)> = None;
            for &x in &steps[0] {
                let dx = i128::from(x) * i128::from(x);
                if best.is_some_and(|(d, _)| dx >= d) {
                    break;
                }
                for &y in &steps[1] {
                    let d = dx + i128::from(y) * i128::from(y);
                    if best.is_some_and(|(b, _)| d >= b) {
                        break;
                    }
                    let mut to = part;
                    to.shift([x, y]);
                    let mut wide = to;
                    wide.lo = wide.lo.map(|v| v - gap + 1);
                    wide.hi = wide.hi.map(|v| v + gap - 1);
                    if self.free(to) && !set.iter().any(|b| wide.overlaps(*b)) {
                        best = Some((d, [x, y]));
                    }
                }
            }
            let Some((_, by)) = best else {
                left_out.push(poses[i].reference.clone());
                continue;
            };
            let mut to = part;
            to.shift(by);
            set.push(to);
            poses[i].x_nm += by[0];
            poses[i].y_nm += by[1];
        }
        poses.retain(|p| !left_out.contains(&p.reference));
        Ok((poses, left_out))
    }
    pub(super) fn place(
        &mut self,
        reference: &'a str,
        count: usize,
        center: Point,
        shape: Bounds,
        requested: Option<&Placement>,
    ) -> Result<Option<(Point, u16)>> {
        let index = self.actual.len() as i64;
        let (cols, x0, y0, dx, dy) = if count <= 12 {
            (4, 24, 23, 24, 22)
        } else {
            (7, 18, 17, 14, 11)
        };
        let row = index / cols;
        let col = if row % 2 == 0 {
            index % cols
        } else {
            cols - 1 - index % cols
        };
        // Slots are measured from the corner of the board area.
        let limits = self.limits;
        let target = [
            (x0 + col * dx - 10) * MM + limits[0][0],
            (y0 + row * dy - 10) * MM + limits[1][0],
        ];
        let anchor = |x: i64, y: i64| {
            let mut site = [x - center[0], y - center[1]];
            if let Some((axis, high)) = shape.edge {
                site[axis] = limits[axis][high as usize]
                    - if high { shape.hi[axis] } else { shape.lo[axis] };
            }
            let mut site = site.map(|v| (v + GRID / 2).div_euclid(GRID) * GRID);
            // A round edge lies closer to the middle away from its centre line.
            if self.round
                && let Some((axis, _)) = shape.edge
                && let Some(by) = self.to_edge(shape.at(site, 0))
            {
                site[axis] += by;
            }
            site
        };
        let fits = |&xy: &Point| {
            let rect = shape.at(xy, 0);
            self.free(rect)
                && !self.defaults.iter().any(|b| rect.overlaps(*b))
                && !self.fixed.iter().any(|(_, b)| rect.overlaps(*b))
                // Beside parts of a saved board, stated positions come first.
                && (self.fixed.is_empty() || !self.actual.iter().any(|(_, b)| rect.overlaps(*b)))
        };
        // Keep default slots independent of partial overrides. Search nearby
        // millimetre sites when an unusually large package blocks a slot.
        let default = Some(anchor(target[0], target[1])).filter(fits).or_else(|| {
            let sites = |axis: usize| {
                let [lo, hi] = limits[axis];
                let step = ((hi - lo) / 150).max(MM);
                (1..(hi - lo + step - 1) / step).map(move |i| lo + i * step)
            };
            sites(1)
                .flat_map(|y| sites(0).map(move |x| anchor(x, y)))
                .filter(fits)
                .min_by_key(|p| {
                    (0..2)
                        .map(|i| (p[i] + center[i] - target[i]).abs())
                        .sum::<i64>()
                })
        });
        if let Some(xy) = default {
            self.defaults.push(shape.at(xy, 0));
        }
        let (xy, angle) = match requested {
            Some(p) => ([p.x_nm, p.y_nm], p.rotation),
            None => {
                let Some(xy) = default else {
                    self.left_out.push(reference.to_owned());
                    return Ok(None);
                };
                (xy, 0)
            }
        };
        let mut rect = shape.at(xy, angle);
        if let Some(side) = requested.and_then(|p| p.edge.as_deref()) {
            let index = SIDES.iter().position(|s| *s == side).context(
                "placements[].edge expected left, right, top or bottom, e.g. edge = left",
            )?;
            let (axis, high) = (index / 2, index % 2 == 1);
            if let Some(marker) = rect.edge {
                let turn = (0..4)
                    .map(|t| t * 90)
                    .find(|t| shape.at([0, 0], *t).edge == Some((axis, high)))
                    .unwrap_or_default();
                ensure!(
                    marker == (axis, high),
                    "rotate {reference} to put its PCB Edge marker on {side}: use rotation {turn}"
                );
            } else {
                // On a round board the edge is where the part leaves the circle.
                let limit = self.rim(rect, axis, high).with_context(|| {
                    format!("{reference} is too far from the middle of the {side} side of this round board to sit on its edge")
                })?[0];
                let end = if high {
                    &mut rect.hi[axis]
                } else {
                    &mut rect.lo[axis]
                };
                rect.overhang = if high { *end - limit } else { limit - *end };
                ensure!(
                    rect.overhang >= 0
                        && rect.lo[axis] < limits[axis][1]
                        && rect.hi[axis] > limits[axis][0],
                    "{reference} courtyard must touch or cross the {side} edge"
                );
                rect.edge = Some((axis, high));
                if high {
                    rect.hi[axis] = limit
                } else {
                    rect.lo[axis] = limit
                }
            }
        }
        if let Some((axis, high)) = rect.edge {
            self.edges.push(json!({"reference":reference,"edge":SIDES[axis*2+high as usize],"overhang_nm":rect.overhang,"marker":shape.edge.is_some()}));
        }
        if self.inside(rect) && !self.accepts(rect) {
            self.problems.push(format!(
                "off-board courtyard for {reference}: it is outside the round board, centre {}, {} mm and diameter {} mm",
                (limits[0][0] + limits[0][1]) as f64 / 2e6,
                (limits[1][0] + limits[1][1]) as f64 / 2e6,
                (limits[0][1] - limits[0][0]) as f64 / 1e6
            ));
        }
        if !self.inside(rect) {
            self.problems.push(self.outside(reference, xy, angle, rect));
        }
        let fixed = self.fixed.iter().map(|(r, b)| (r.as_str(), b));
        for (other, b) in fixed.chain(self.actual.iter().map(|(r, b)| (*r, b))) {
            if rect.overlaps(*b) {
                let by = rect.needed(*b).map(|v| v as f64 / 1e6);
                self.problems.push(format!(
                    "overlapping courtyards: {reference} and {other} (move {reference} by {:+.2} mm in x or {:+.2} mm in y)",
                    by[0], by[1]
                ));
            }
        }
        self.actual.push((reference, rect));
        self.poses.push(Placement {
            reference: reference.to_owned(),
            x_nm: xy[0],
            y_nm: xy[1],
            rotation: angle,
            edge: requested.and_then(|p| p.edge.clone()),
        });
        Ok(Some((xy, angle)))
    }
    /// Why a part is off the board, and where it would fit.
    fn outside(&self, reference: &str, xy: Point, angle: u16, rect: Bounds) -> String {
        if let Some((axis, high)) = rect.edge {
            let side = SIDES[axis * 2 + usize::from(high)];
            let place = match self.along_edge(rect, &[], 1) {
                Some(by) => format!(
                    "Put it at x_nm {}, y_nm {} (rotation {angle}), leave out its placement, or pass spread:true",
                    xy[0] + by[0],
                    xy[1] + by[1]
                ),
                None => "It is too wide for this side. Turn it to another side".to_owned(),
            };
            return format!(
                "{reference} belongs on the board edge: with rotation {angle} its edge side must lie on the {side} edge of the board. {place}"
            );
        }
        let out = [0, 1].map(|i| {
            (self.limits[i][0] - rect.lo[i])
                .max(rect.hi[i] - self.limits[i][1])
                .max(0) as f64
                / 1e6
        });
        format!(
            "off-board courtyard for {reference} (outside by {:.2} mm in x, {:.2} mm in y)",
            out[0], out[1]
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marked_edge_defaults_and_rotation() -> Result<()> {
        let fp = root(
            r#"(footprint "Demo" (fp_rect (start -4 -5)(end 4 6)(layer "F.CrtYd"))(fp_text user "PCB Edge" (at 0 4)))"#,
        )?;
        let shape = Bounds::courtyard(&fp)?;
        let mut plan = Plan::new(LIMITS);
        let (xy, _) = plan.place("J1", 2, [0, 0], shape, None)?.unwrap();
        assert_eq!(xy[1], 76 * MM);
        assert_eq!(plan.edges[0]["overhang_nm"], 2 * MM);
        let mut p = Placement {
            reference: "J2".into(),
            x_nm: 106 * MM,
            y_nm: 45 * MM,
            rotation: 90,
            edge: Some("left".into()),
        };
        assert!(plan.place("J2", 2, [0, 0], shape, Some(&p)).is_err());
        p.edge = Some("right".into());
        plan.place("J2", 2, [0, 0], shape, Some(&p))?;
        assert_eq!(plan.edges[1]["edge"], "right");
        Ok(())
    }
    #[test]
    fn reports_every_overlap_and_spreads_parts() -> Result<()> {
        let fp = root(r#"(footprint "Demo" (fp_rect (start -4 -2)(end 4 2)(layer "F.CrtYd")))"#)?;
        let shape = Bounds::courtyard(&fp)?;
        let edge = Bounds::courtyard(&root(
            r#"(footprint "Edge" (fp_rect (start -4 -5)(end 4 6)(layer "F.CrtYd"))(fp_text user "PCB Edge" (at 0 4)))"#,
        )?)?;
        let names = ["R1", "R2", "R3", "R4", "R5"];
        let at = |r: &str, x: i64, y: i64| Placement {
            reference: r.into(),
            x_nm: x * MM,
            y_nm: y * MM,
            rotation: 0,
            edge: None,
        };
        let build = |poses: &[Placement]| -> Result<Plan> {
            let mut plan = Plan::new(LIMITS);
            for (r, p) in names.iter().zip(poses) {
                plan.place(r, 6, [0, 0], shape, Some(p))?;
            }
            plan.place("J1", 6, [0, 0], edge, Some(&poses[5]))?;
            Ok(plan)
        };
        let mut poses: Vec<_> = names.iter().map(|r| at(r, 40, 70)).collect();
        poses.push(at("J1", 41, 76));
        let plan = build(&poses)?;
        let message = plan.finish().unwrap_err().to_string();
        assert_eq!(message.matches("overlapping").count(), 15, "{message}");
        assert!(message.contains("R1 (move R2 by"), "{message}");
        let (fixed, left_out) = plan.spread()?;
        assert!(left_out.is_empty());
        build(&fixed)?.finish()?;
        // The connector stays on its edge.
        assert_eq!(fixed[5].y_nm, 76 * MM);
        // Placements that already fit are returned unchanged.
        assert_eq!(json!(build(&fixed)?.spread()?.0), json!(fixed));
        Ok(())
    }
}

#[derive(Debug, serde::Deserialize, serde::Serialize, Default)]
#[serde(deny_unknown_fields)]
pub struct BoardSize {
    pub width_nm: Option<i64>,
    pub height_nm: Option<i64>,
    pub origin: Option<Point>,
    pub margin_nm: Option<i64>,
    pub grid_nm: Option<i64>,
    pub corner_radius_nm: Option<i64>,
    /// A round board. `origin` is the corner of the square around it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter_nm: Option<i64>,
}
impl BoardSize {
    /// The stated width and height.
    pub fn area(&self) -> Option<Point> {
        self.diameter_nm
            .map(|d| [d, d])
            .or(self.width_nm.zip(self.height_nm).map(|(w, h)| [w, h]))
    }
}

fn envelope(n: &Node) -> Result<(Point, Point)> {
    let mut lo = [i64::MAX; 2];
    let mut hi = [i64::MIN; 2];
    for fp in n.all("footprint") {
        let at = fp.all("at").next().context("missing footprint pose")?;
        let angle = at.arg(3).parse::<f64>().unwrap_or(0.).rem_euclid(360.);
        let shape =
            Bounds::courtyard(fp).with_context(|| format!("check courtyard for {}", fp.arg(1)))?;
        let xy = pos(at)?;
        for x in [shape.lo[0], shape.hi[0]] {
            for y in [shape.lo[1], shape.hi[1]] {
                let (s, c) = angle.to_radians().sin_cos();
                let p = [x as f64 * c + y as f64 * s, y as f64 * c - x as f64 * s];
                for i in 0..2 {
                    let v = xy[i] + p[i].round() as i64;
                    lo[i] = lo[i].min(v);
                    hi[i] = hi[i].max(v);
                }
            }
        }
    }
    ensure!(
        lo[0] < hi[0] && lo[1] < hi[1],
        "place parts before automatic sizing"
    );
    Ok((lo, hi))
}

pub fn size_review(text: &str, model: &Value) -> Result<Value> {
    let n = root(text)?;
    let (lo, hi) = envelope(&n)?;
    let size: Point = serde_json::from_value(model["edge_bbox_size_nm"].clone())
        .context("outline size unavailable")?;
    let span = [0, 1].map(|i| hi[i] - lo[i]);
    let area = |s: Point| s[0] as f64 * s[1] as f64;
    let ratio = area(size) / area(span);
    // On a small board the default margin alone can exceed twice the courtyards.
    // Never call the outline that resize() itself fits oversized.
    let fitted = span.map(|v| v + 2 * (MARGIN + FIT_GRID));
    let oversized = (ratio > 2. && area(size) > area(fitted))
        || (0..2).any(|i| size[i] > fitted[i].max(2 * span[i]));
    Ok(json!({"courtyard_bounds_nm":[lo,hi],"outline_area_ratio":ratio,"oversized":oversized}))
}

/// The one graphic that is the whole outline, a rectangle or a circle, and the
/// corners of the area it covers.
pub(super) fn rectangle<'a, 'b>(n: &'a Node<'b>) -> Result<(&'a Node<'b>, Point, Point)> {
    let mut edges = n.kids.iter().filter(|v| v.field("layer") == "Edge.Cuts");
    let r = edges.next().context("missing Edge.Cuts")?;
    ensure!(
        matches!(r.tag(), "gr_rect" | "gr_circle") && edges.next().is_none() && !locked(r),
        "requires one unlocked rectangular or circular outline"
    );
    if r.tag() == "gr_circle" {
        let (lo, hi, _) = circle_bounds(r)?;
        return Ok((r, lo, hi));
    }
    let a = pos(r.all("start").next().context("outline start")?)?;
    let b = pos(r.all("end").next().context("outline end")?)?;
    Ok((
        r,
        [0, 1].map(|i| a[i].min(b[i])),
        [0, 1].map(|i| a[i].max(b[i])),
    ))
}

pub fn resize(
    text: &str,
    options: &BoardSize,
    edges: &[Value],
    mut uuid: impl FnMut() -> Result<String>,
) -> Result<String> {
    let n = root(text)?;
    let (rect, old_lo, old_hi) = rectangle(&n)?;
    let circle = options.diameter_nm.is_some();
    ensure!(
        !circle
            || [
                options.width_nm,
                options.height_nm,
                options.corner_radius_nm,
                options.margin_nm,
                options.grid_nm
            ]
            .iter()
            .all(Option::is_none),
        "diameter_nm makes a round board. Combine it only with origin"
    );
    ensure!(
        options.area().is_some() || rect.tag() == "gr_rect",
        "a round outline is not fitted to the parts. Pass diameter_nm, or width_nm and height_nm for a rectangle"
    );
    let stated = options.area();
    let (width, height) = stated.map_or((options.width_nm, options.height_nm), |a| {
        (Some(a[0]), Some(a[1]))
    });
    let (mut lo, mut hi) = match (width, height) {
        (Some(w), Some(h)) => {
            ensure!(
                (1..=2_000_000_000).contains(&w) && (1..=2_000_000_000).contains(&h),
                "invalid board dimensions"
            );
            let lo = options.origin.unwrap_or(old_lo);
            edit::point(lo)?;
            (lo, [lo[0] + w, lo[1] + h])
        }
        (None, None) => {
            ensure!(options.origin.is_none(), "origin requires width and height");
            let (lo, hi) = envelope(&n)?;
            let m = options.margin_nm.unwrap_or(MARGIN);
            let grid = options.grid_nm.unwrap_or(FIT_GRID);
            ensure!(
                (0..=100 * MM).contains(&m) && (1..=10 * MM).contains(&grid),
                "invalid margin or grid"
            );
            (
                lo.map(|v| (v - m).div_euclid(grid) * grid),
                hi.map(|v| (v + m + grid - 1).div_euclid(grid) * grid),
            )
        }
        _ => anyhow::bail!("provide both width_nm and height_nm"),
    };
    // Preserve the placement planner's connector alignment, including user-designated edges.
    for edge in edges {
        let side = SIDES
            .iter()
            .position(|s| edge["edge"] == *s)
            .context("unknown connector edge")?;
        let i = side / 2;
        let (v, old) = if side % 2 == 0 {
            (&mut lo[i], old_lo[i])
        } else {
            (&mut hi[i], old_hi[i])
        };
        // A stated size was already the area the parts were placed in.
        if stated.is_some() {
            ensure!(
                options.origin.is_none_or(|o| o == old_lo),
                "board would move an aligned connector off its edge"
            );
            continue;
        }
        *v = old;
    }
    let stroke = || -> Result<_> { Ok(rect.all("stroke").next().context("outline stroke")?.s) };
    if circle {
        // The centre is a whole number of nanometres, so an odd diameter is refused.
        let d = hi[0] - lo[0];
        ensure!(
            d % 2 == 0 && d >= 2 * MM,
            "diameter_nm must be even and at least 2 mm"
        );
        let c = lo.map(|v| v + d / 2);
        let out = format!(
            "(gr_circle(center {})(end {}){}(fill no)(layer \"Edge.Cuts\")(uuid \"{}\"))",
            edit::point(c)?,
            edit::point([c[0] + d / 2, c[1]])?,
            stroke()?,
            uuid()?
        );
        return edit::apply(text, vec![(rect.r.clone(), out)]);
    }
    let radius = options.corner_radius_nm.unwrap_or(0);
    ensure!(
        radius >= 0 && (0..2).all(|i| radius < (hi[i] - lo[i] + 1) / 2),
        "invalid corner radius: it must be under half the shorter side. For a round board pass diameter_nm alone"
    );
    if radius == 0 && rect.tag() == "gr_circle" {
        let out = format!(
            "(gr_rect(start {})(end {}){}(fill no)(layer \"Edge.Cuts\")(uuid \"{}\"))",
            edit::point(lo)?,
            edit::point(hi)?,
            stroke()?,
            uuid()?
        );
        return edit::apply(text, vec![(rect.r.clone(), out)]);
    }
    if radius == 0 {
        return edit::apply(
            text,
            vec![
                (
                    rect.all("start").next().unwrap().r.clone(),
                    format!("(start {})", edit::point(lo)?),
                ),
                (
                    rect.all("end").next().unwrap().r.clone(),
                    format!("(end {})", edit::point(hi)?),
                ),
            ],
        );
    }
    let stroke = stroke()?;
    let mut out = String::new();
    let corners = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
    let offset = |a: Point, b: Point| [0, 1].map(|i| a[i] + (b[i] - a[i]).signum() * radius);
    for i in 0..4 {
        let a = corners[i];
        let b = corners[(i + 1) % 4];
        let start = offset(a, b);
        let end = offset(b, a);
        let next = offset(b, corners[(i + 2) % 4]);
        let mid = [0, 1].map(|j| {
            b[j] + (((end[j] + next[j] - 2 * b[j]) as f64) * (1. - std::f64::consts::FRAC_1_SQRT_2))
                .round() as i64
        });
        out += &format!(
            "(gr_line(start {})(end {}){stroke}(layer \"Edge.Cuts\")(uuid \"{}\"))\n(gr_arc(start {})(mid {})(end {}){stroke}(layer \"Edge.Cuts\")(uuid \"{}\"))\n",
            edit::point(start)?,
            edit::point(end)?,
            uuid()?,
            edit::point(end)?,
            edit::point(mid)?,
            edit::point(next)?,
            uuid()?
        );
    }
    edit::apply(text, vec![(rect.r.clone(), out)])
}

#[cfg(test)]
mod sizing_tests {
    use super::*;
    #[test]
    fn default_fit_of_a_small_board_is_not_oversized() -> Result<()> {
        // 26.5 x 6.1 mm of parts: a 3 mm margin gives about 2.5 times the area.
        let src = r#"(kicad_pcb (gr_rect(start 10 10)(end 110 80)(stroke(width 0.05))(layer "Edge.Cuts"))(footprint "J"(layer "F.Cu")(at 50 40)(fp_rect(start -13.25 -3.05)(end 13.25 3.05)(layer "F.CrtYd"))))"#;
        let review = |options: BoardSize| -> Result<Value> {
            let text = resize(src, &options, &[], || Ok("id".into()))?;
            let (_, lo, hi) = rectangle(&root(&text)?)?;
            size_review(
                &text,
                &json!({"edge_bbox_size_nm":[hi[0] - lo[0], hi[1] - lo[1]]}),
            )
        };
        let fit = review(BoardSize::default())?;
        assert!(fit["outline_area_ratio"].as_f64().unwrap() > 2.);
        assert_eq!(fit["oversized"], false);
        for (w, h) in [(100, 70), (33, 20), (60, 12)] {
            let v = review(BoardSize {
                width_nm: Some(w * MM),
                height_nm: Some(h * MM),
                ..Default::default()
            })?;
            assert_eq!(v["oversized"], true, "{w} x {h}");
        }
        Ok(())
    }
    #[test]
    fn round_board() -> Result<()> {
        let src = r#"(kicad_pcb (gr_rect(start 10 10)(end 110 80)(stroke(width 0.05))(fill no)(layer "Edge.Cuts")(uuid "a")))"#;
        let size = |d| BoardSize {
            diameter_nm: Some(d),
            ..Default::default()
        };
        let made = resize(src, &size(70 * MM), &[], || Ok("id".into()))?;
        let n = root(&made)?;
        let c = n.all("gr_circle").next().unwrap();
        assert_eq!(pos(c.all("center").next().unwrap())?, [45 * MM, 45 * MM]);
        assert_eq!(pos(c.all("end").next().unwrap())?, [80 * MM, 45 * MM]);
        assert_eq!(
            inspect(&made)?["edge_bbox_size_nm"],
            json!([70 * MM, 70 * MM])
        );
        assert_eq!(outline::loops(&n)?.len(), 1);
        // It can be changed again, but not fitted.
        let small = resize(&made, &size(50 * MM), &[], || Ok("id".into()))?;
        assert_eq!(rectangle(&root(&small)?)?.2, [60 * MM, 60 * MM]);
        assert!(resize(&made, &BoardSize::default(), &[], || Ok("id".into())).is_err());
        let square = BoardSize {
            width_nm: Some(40 * MM),
            height_nm: Some(30 * MM),
            ..Default::default()
        };
        let back = resize(&made, &square, &[], || Ok("id".into()))?;
        assert_eq!(rectangle(&root(&back)?)?.2, [50 * MM, 40 * MM]);
        let mixed = BoardSize {
            corner_radius_nm: Some(MM),
            ..size(70 * MM)
        };
        assert!(resize(src, &mixed, &[], || Ok("id".into())).is_err());
        assert!(resize(src, &size(70 * MM + 1), &[], || Ok("id".into())).is_err());
        Ok(())
    }
    #[test]
    fn parts_stay_on_a_round_board() -> Result<()> {
        let fp = root(r#"(footprint "R" (fp_rect (start -2 -2)(end 2 2)(layer "F.CrtYd")))"#)?;
        let part = Bounds::courtyard(&fp)?;
        let at = |x: i64, y: i64| Placement {
            reference: "R1".into(),
            x_nm: x * MM,
            y_nm: y * MM,
            rotation: 0,
            edge: None,
        };
        let plan = |p: Placement| -> Result<Plan> {
            let mut plan = Plan::new([[10 * MM, 80 * MM]; 2]);
            plan.round = true;
            plan.place("R1", 1, [0, 0], part, Some(&p))?;
            Ok(plan)
        };
        plan(at(45, 45))?.finish()?;
        plan(at(45, 77))?.finish()?;
        let corner = plan(at(14, 14))?;
        let message = corner.finish().unwrap_err().to_string();
        assert!(message.contains("round board"), "{message}");
        let mut plan = Plan::new([[10 * MM, 80 * MM]; 2]);
        plan.round = true;
        let names: Vec<_> = (1..=30).map(|i| format!("R{i}")).collect();
        for name in &names {
            plan.place(name, 30, [0, 0], part, None)?;
        }
        plan.finish()?;
        assert!(
            plan.actual
                .iter()
                .all(|(_, b)| b.in_circle(&plan.limits, true))
        );
        Ok(())
    }
    #[test]
    fn edge_connector_on_a_round_board() -> Result<()> {
        let edge = Bounds::courtyard(&root(
            r#"(footprint "Edge" (fp_rect (start -5 -4)(end 5 5)(layer "F.CrtYd"))(fp_text user "PCB Edge" (at 0 4)))"#,
        )?)?;
        let at = |x: i64, y: i64, rotation| Placement {
            reference: "J1".into(),
            x_nm: x * MM,
            y_nm: y * MM,
            rotation,
            edge: None,
        };
        let plan = |p: Option<Placement>| -> Result<Plan> {
            let mut plan = Plan::new([[10 * MM, 80 * MM]; 2]);
            plan.round = true;
            plan.place("J1", 20, [0, 0], edge, p.as_ref())?;
            Ok(plan)
        };
        // By itself it lands on the circle, not on the square around it.
        let own = plan(None)?;
        own.finish()?;
        let r = 35. * MM as f64;
        let (_, b) = own.actual[0];
        let far = (b.lo[0] - 45 * MM).abs().max((b.hi[0] - 45 * MM).abs()) as f64;
        assert!((b.hi[1] - 45 * MM) as f64 <= (r * r - far * far).sqrt() + 1.);
        for (rotation, side) in [(0, "bottom"), (90, "right"), (180, "top"), (270, "left")] {
            // In the middle of the board: refused, with the rule and a place that works.
            let wrong = plan(Some(at(45, 45, rotation)))?;
            let message = wrong.finish().unwrap_err().to_string();
            assert!(message.contains(&format!("the {side} edge")), "{message}");
            assert!(!message.contains("larger"), "{message}");
            let (fixed, left_out) = wrong.spread()?;
            assert!(left_out.is_empty());
            let told = format!("x_nm {}, y_nm {}", fixed[0].x_nm, fixed[0].y_nm);
            assert!(message.contains(&told), "{message} / {told}");
            plan(Some(fixed[0].clone()))?.finish()?;
        }
        Ok(())
    }
    #[test]
    fn new_parts_keep_clear_of_saved_ones() -> Result<()> {
        let part = Bounds::courtyard(&root(
            r#"(footprint "R" (fp_rect (start -2 -2)(end 2 2)(layer "F.CrtYd")))"#,
        )?)?;
        let hole = Bounds::occupied(&root(
            r#"(footprint "H" (layer "F.Cu")(at 20 20 45)(fp_circle (center 0 0)(end 3 0)(layer "F.CrtYd")))"#,
        )?)?
        .unwrap();
        let small = || {
            let mut plan = Plan::new([[10 * MM, 30 * MM]; 2]);
            plan.fixed.push(("H1".into(), hole));
            plan
        };
        let names: Vec<_> = (1..=30).map(|i| format!("R{i}")).collect();
        let mut plan = small();
        let mut placed = 0;
        for name in &names {
            placed += usize::from(plan.place(name, 30, [0, 0], part, None)?.is_some());
        }
        // Some fit. The rest are named, and nothing lies on the hole or off the board.
        plan.finish()?;
        assert!(placed > 4 && placed + plan.left_out.len() == 30);
        assert!(
            plan.actual
                .iter()
                .all(|(_, b)| plan.free(*b) && !b.overlaps(hole))
        );
        // A stated position on the hole is refused by name, and spread moves the part.
        let on = Placement {
            reference: "R1".into(),
            x_nm: 20 * MM,
            y_nm: 20 * MM,
            rotation: 0,
            edge: None,
        };
        let mut plan = small();
        plan.place("R1", 1, [0, 0], part, Some(&on))?;
        assert!(plan.finish().unwrap_err().to_string().contains("R1 and H1"));
        let (moved, left_out) = plan.spread()?;
        assert!(left_out.is_empty());
        assert_ne!([moved[0].x_nm, moved[0].y_nm], [on.x_nm, on.y_nm]);
        Ok(())
    }
    #[test]
    fn fit_and_round() -> Result<()> {
        let src = r#"(kicad_pcb (gr_rect(start 10 10)(end 110 80)(stroke(width 0.05))(layer "Edge.Cuts"))(footprint "J"(layer "F.Cu")(at 15 25 90)(fp_rect(start -2 -4)(end 2 4)(layer "F.CrtYd"))))"#;
        let fit = resize(
            src,
            &BoardSize::default(),
            &[json!({"edge":"left"})],
            || Ok("id".into()),
        )?;
        let (_, lo, hi) = rectangle(&root(&fit)?)?;
        assert_eq!(lo, [10 * MM, 20 * MM]);
        assert_eq!(hi, [22 * MM, 30 * MM]);
        let options = BoardSize {
            corner_radius_nm: Some(MM),
            ..Default::default()
        };
        let rounded = resize(src, &options, &[], || Ok("id".into()))?;
        let n = root(&rounded)?;
        assert_eq!(n.all("gr_arc").count(), 4);
        assert_eq!(n.all("gr_line").count(), 4);
        assert!(resize(&rounded, &options, &[], || Ok("id".into())).is_err());
        Ok(())
    }
}
