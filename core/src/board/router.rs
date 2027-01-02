//! Native multilayer maze router. Grid cells index trace centres, never board pixels.
mod again;
pub(super) mod classes;
mod constraints;
mod existing;
mod planes;
mod rescue;
mod shove;
mod stitch;
mod watch;
pub use super::specctra::Copper;
use super::{
    specctra::{Design, Land},
    *,
};
pub use again::reroute;
pub use constraints::Constraints;
use constraints::{Fixed, Planner};
pub use planes::Plane;
pub use shove::{Shove, shove};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap},
    time::{Duration, Instant},
};
pub use stitch::stitch;
use watch::late;
pub use watch::{Progress, Watch, progress, stop, stopped};

const STEP: i64 = 50_000;
const WALL: u16 = u16::MAX;
const INF: u32 = u32::MAX;
pub const LAYERS: [&str; 8] = [
    "F.Cu", "B.Cu", "In1.Cu", "In2.Cu", "In3.Cu", "In4.Cu", "In5.Cu", "In6.Cu",
];
type Pt = [i64; 2];

#[derive(Clone, Copy, Default)]
struct Cell {
    track: [u16; 8],
    via: u16,
}
fn merge(cell: &mut u16, owner: u16) {
    if *cell == 0 {
        *cell = owner
    } else if *cell != owner {
        *cell = WALL
    }
}
fn accepts(cell: u16, net: u16) -> bool {
    cell == 0 || cell == net
}
fn sq(x: i64) -> i64 {
    x * x
}
fn distance(p: Pt, pad: &Land) -> i64 {
    if let Some(t) = &pad.tilt {
        let q = super::turned([p[0] - t.mid[0], p[1] - t.mid[1]], -t.angle);
        let [dx, dy] = [0, 1].map(|k| (q[k].abs() - t.half[k] + pad.radius).max(0));
        return ((sq(dx) + sq(dy)) as f64).sqrt() as i64 - pad.radius;
    }
    let [dx, dy] = [0, 1].map(|k| {
        (pad.lo[k] + pad.radius - p[k])
            .max(p[k] - pad.hi[k] + pad.radius)
            .max(0)
    });
    ((sq(dx) + sq(dy)) as f64).sqrt() as i64 - pad.radius
}
fn polygon(p: Pt, pts: &[Pt]) -> i64 {
    let [x, y] = p.map(|v| v as f64);
    let mut best = f64::INFINITY;
    let mut inside = false;
    for (a, b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
        let [u, v] = a.map(|q| q as f64);
        let dx = (b[0] - a[0]) as f64;
        let dy = (b[1] - a[1]) as f64;
        if dx == 0. && dy == 0. {
            continue;
        }
        let t = (((x - u) * dx + (y - v) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
        best = best.min((x - u - t * dx).powi(2) + (y - v - t * dy).powi(2));
        if (v > y) != (v + dy > y) && x < u + dx * (y - v) / dy {
            inside = !inside
        }
    }
    if inside { 0 } else { best.sqrt() as i64 }
}

struct Grid {
    layers: usize,
    w: usize,
    n: usize,
    origin: Pt,
}
impl Grid {
    fn xy(&self, i: usize) -> Pt {
        let j = i % self.n;
        [
            self.origin[0] + (j % self.w) as i64 * STEP,
            self.origin[1] + (j / self.w) as i64 * STEP,
        ]
    }
    fn rect(&self, a: Pt, b: Pt, pad: i64) -> impl Iterator<Item = usize> + use<> {
        let w = self.w;
        let h = self.n / w;
        let [x, y] = [0, 1].map(|k| (a[k] - self.origin[k] - pad).div_euclid(STEP).max(0) as usize);
        let [u, v] = [0, 1].map(|k| (b[k] - self.origin[k] + pad).div_euclid(STEP).max(0) as usize);
        (y..=v.min(h - 1)).flat_map(move |r| (x..=u.min(w - 1)).map(move |c| r * w + c))
    }
    fn metric(&self, i: usize, j: usize) -> u32 {
        let (a, b) = (i % self.n, j % self.n);
        let dx = (a % self.w).abs_diff(b % self.w);
        let dy = (a / self.w).abs_diff(b / self.w);
        (10 * dx.max(dy) + 4 * dx.min(dy)) as u32
    }
}
#[derive(Clone)]
struct Pin {
    terminal: String,
    /// Index into `Design::pads`, or None for a group of preserved copper.
    pad: Option<usize>,
    net: u16,
    sites: Vec<usize>,
    center: usize,
}
#[derive(Clone)]
struct Link {
    net: u16,
    a: usize,
    b: usize,
    length: u32,
}
struct Forest {
    root: Vec<usize>,
    sites: Vec<Vec<usize>>,
}
impl Forest {
    fn new(pins: &[Pin]) -> Self {
        Self {
            root: (0..pins.len()).collect(),
            sites: pins.iter().map(|p| p.sites.clone()).collect(),
        }
    }
    fn join(&mut self, a: usize, b: usize, path: &[usize]) {
        let (a, b) = (self.root[a], self.root[b]);
        if a == b {
            return;
        }
        let other = std::mem::take(&mut self.sites[b]);
        self.sites[a].extend(other);
        self.sites[a].extend_from_slice(path);
        for r in &mut self.root {
            if *r == b {
                *r = a
            }
        }
    }
}
struct Search {
    cost: Vec<u32>,
    prev: Vec<u32>,
    goal: Vec<bool>,
    visited: Vec<usize>,
    queue: BinaryHeap<Reverse<(u32, u32, usize)>>,
    deadline: Instant,
    via_cost: u32,
    /// The last search ended at its size limit, so there may still be a way.
    capped: bool,
}
/// Searcher dimensions of one occupancy plane. Each distinct net-class
/// profile has its own plane, stamped with exact pairwise clearances, so a
/// search checks only the cell under a candidate centre.
#[derive(Clone, Copy, PartialEq)]
struct Prof {
    width: i64,
    via: i64,
    clearance: i64,
}
type Planes = Vec<Vec<Cell>>;
/// What a layer change costs, in tenths of a grid step: first as much as a
/// 7.5 mm detour, then less when connections stay open.
const VIA: u32 = 1500;
const VIA_LAST: u32 = 350;
/// Passes that look for fewer layer changes once everything is connected.
const FEWER: u32 = 30;
/// Passes without fewer open connections before single tracks are moved.
const STALE: u32 = 2;
impl Search {
    fn new(n: usize, deadline: Instant) -> Self {
        Self {
            cost: vec![INF; n],
            prev: vec![INF; n],
            goal: vec![false; n],
            visited: vec![],
            queue: BinaryHeap::new(),
            deadline,
            via_cost: VIA,
            capped: false,
        }
    }
    fn find(
        &mut self,
        g: &Grid,
        cells: &[Cell],
        net: u16,
        src: &[usize],
        dst: &[usize],
        bias: u32,
    ) -> Result<Option<Vec<usize>>> {
        let price = |at: usize, layer: Option<usize>| {
            let c = &cells[at];
            accepts(layer.map_or(c.via, |l| c.track[l]), net).then_some(0)
        };
        let (src, dst) = longer_first(src, dst);
        self.walk(g, price, src, dst, bias, 220_000)
    }
    /// Like `find`, but tracks that can move may be crossed. A step costs
    /// `toll` more there, and `past` more for each time that tracks had to
    /// give way at that place before.
    #[allow(clippy::too_many_arguments)]
    fn through(
        &mut self,
        g: &Grid,
        [cells, hard, own]: [&[Cell]; 3],
        rescue::Prices {
            toll, past, bias, ..
        }: rescue::Prices,
        worn: &[u16],
        net: u16,
        src: &[usize],
        dst: &[usize],
    ) -> Result<Option<Vec<usize>>> {
        let price = |at: usize, layer: Option<usize>| {
            let pick = |c: &Cell| layer.map_or(c.via, |l| c.track[l]);
            // Two holes of one net need their distance as well.
            if layer.is_none() && !accepts(own[at].via, net) {
                return None;
            }
            let before = layer.map_or(0, |l| past * u32::from(worn[rescue::spot(g, at + l * g.n)]));
            if accepts(pick(&cells[at]), net) {
                return Some(before);
            }
            let each = if layer.is_none() { 8 * toll } else { toll };
            accepts(pick(&hard[at]), net).then_some(before + each)
        };
        let (src, dst) = longer_first(src, dst);
        self.walk(g, price, src, dst, bias, 900_000)
    }
    /// Cheapest path between two groups of sites. `price` is the extra cost of
    /// a cell for a track on a layer, or for a via (`None`), if it may be used.
    fn walk(
        &mut self,
        g: &Grid,
        price: impl Fn(usize, Option<usize>) -> Option<u32>,
        src: &[usize],
        dst: &[usize],
        bias: u32,
        most: usize,
    ) -> Result<Option<Vec<usize>>> {
        ensure!(!late(self.deadline), "native autoroute timeout");
        for i in self.visited.drain(..) {
            self.cost[i] = INF
        }
        self.queue.clear();
        let target = dst[0];
        for &i in dst {
            self.goal[i] = true
        }
        for &i in src {
            if self.cost[i] == 0 || price(i % g.n, Some(i / g.n)).is_none() {
                continue;
            }
            self.visited.push(i);
            self.cost[i] = 0;
            self.prev[i] = INF;
            self.queue
                .push(Reverse((g.metric(i, target) * bias / 10, 0, i)));
        }
        let mut result = Ok(None);
        self.capped = false;
        let w = g.w as isize;
        let mut expanded = 0;
        while let Some(Reverse((_, cost, i))) = self.queue.pop() {
            if cost != self.cost[i] {
                continue;
            }
            if self.goal[i] {
                let mut path = vec![i];
                let mut node = i;
                while self.prev[node] != INF {
                    node = self.prev[node] as usize;
                    path.push(node);
                }
                result = Ok(Some(path));
                break;
            }
            expanded += 1;
            if expanded > most {
                self.capped = true;
                break;
            }
            if expanded % 4096 == 0 && late(self.deadline) {
                result = Err(anyhow::anyhow!("native autoroute timeout"));
                break;
            }
            let l = i / g.n;
            let at = i % g.n;
            let last = self.prev[i];
            for (k, d) in [-1, 1, w, -w, w - 1, w + 1, -w - 1, -w + 1]
                .into_iter()
                .chain(std::iter::repeat_n(0, g.layers))
                .enumerate()
            {
                let (j, extra) = if d == 0 {
                    let target_layer = k - 8;
                    if target_layer == l {
                        continue;
                    }
                    let (Some(hole), Some(track)) =
                        (price(at, None), price(at, Some(target_layer)))
                    else {
                        continue;
                    };
                    (at + target_layer * g.n, self.via_cost + hole + track)
                } else {
                    // The board perimeter has a solid guard ring on both layers.
                    let next = at.wrapping_add_signed(d);
                    let Some(toll) = price(next, Some(l)) else {
                        continue;
                    };
                    let bend = if last != INF && i as isize - last as isize != d {
                        16
                    } else {
                        0
                    };
                    // Alternate preferred inner-layer directions to reduce channel contention.
                    let penalty = if l >= 2 && k < 4 && (k / 2 != l % 2) {
                        2
                    } else {
                        0
                    };
                    (
                        next + l * g.n,
                        if k < 4 {
                            10 + bend + penalty + toll
                        } else {
                            14 + bend + toll
                        },
                    )
                };
                let score = cost + extra;
                if score >= self.cost[j] {
                    continue;
                }
                if self.cost[j] == INF {
                    self.visited.push(j)
                }
                self.cost[j] = score;
                self.prev[j] = i as u32;
                self.queue
                    .push(Reverse((score + g.metric(j, target) * bias / 10, score, j)));
            }
        }
        for &i in dst {
            self.goal[i] = false
        }
        result
    }
}

/// The search goes from the longer end to the shorter one.
fn longer_first<'a>(a: &'a [usize], b: &'a [usize]) -> (&'a [usize], &'a [usize]) {
    if a.len() >= b.len() { (a, b) } else { (b, a) }
}

// Centre-to-centre exclusion kernels for trace/trace, trace/via and via/via.
struct Brush(Vec<(isize, bool, bool)>);
impl Brush {
    fn new(g: &Grid, track: i64, via: i64) -> Self {
        let r = (track.max(via) + STEP - 1) / STEP;
        let mut v = vec![];
        for y in -r..=r {
            for x in -r..=r {
                let dist = sq(x * STEP) + sq(y * STEP);
                let t = dist < sq(track);
                let h = dist < sq(via);
                if t || h {
                    v.push(((y * g.w as i64 + x) as isize, t, h))
                }
            }
        }
        Self(v)
    }
    fn stamp(&self, cells: &mut [Cell], at: usize, layer: Option<usize>, net: u16) {
        for &(offset, trace, via) in &self.0 {
            let Some(c) = cells.get_mut(at.wrapping_add_signed(offset)) else {
                continue;
            };
            if trace {
                if let Some(l) = layer {
                    merge(&mut c.track[l], net)
                } else {
                    for m in &mut c.track {
                        merge(m, net)
                    }
                }
            }
            if via {
                merge(&mut c.via, if layer.is_some() { net } else { WALL })
            }
        }
    }
}

/// Distance from a point to a closed segment.
fn seg(p: Pt, a: Pt, b: Pt) -> f64 {
    let [x, y] = [(p[0] - a[0]) as f64, (p[1] - a[1]) as f64];
    let [dx, dy] = [(b[0] - a[0]) as f64, (b[1] - a[1]) as f64];
    let l = dx * dx + dy * dy;
    let t = if l == 0. {
        0.
    } else {
        ((x * dx + y * dy) / l).clamp(0., 1.)
    };
    (x - t * dx).hypot(y - t * dy)
}
fn class<'a>(d: &'a Design, net: &str) -> &'a specctra::Class {
    &d.classes[d.class_of.get(net).copied().unwrap_or(0)]
}

/// Static obstacles of one plane, for a searcher with profile `s`. Pins are
/// returned only for nets that search on this plane (`mine`).
fn obstacles(
    d: &Design,
    g: &Grid,
    ids: &BTreeMap<String, u16>,
    s: Prof,
    mine: &dyn Fn(u16) -> bool,
    necks: &[Neck],
    deadline: Instant,
) -> Result<(Vec<Cell>, Vec<Pin>)> {
    let wall = Cell {
        track: [WALL; 8],
        via: WALL,
    };
    let mut cells = vec![wall; g.n];
    let h = g.n / g.w;
    // Even-odd scanline fill over every outline loop leaves cutouts walled.
    // The outermost rows and columns stay solid as the search guard ring.
    for r in 1..h - 1 {
        let y = g.origin[1] + r as i64 * STEP;
        let mut xs = vec![];
        for l in &d.outline {
            for (a, b) in l.iter().zip(l.iter().cycle().skip(1)) {
                if (a[1] > y) != (b[1] > y) {
                    xs.push(
                        a[0] as f64
                            + (y - a[1]) as f64 * (b[0] - a[0]) as f64 / (b[1] - a[1]) as f64,
                    );
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        for span in xs.as_chunks::<2>().0 {
            let lo = ((span[0] - g.origin[0] as f64) / STEP as f64)
                .ceil()
                .max(1.) as usize;
            let hi = ((span[1] - g.origin[0] as f64) / STEP as f64)
                .floor()
                .min((g.w - 2) as f64);
            if hi < 1. {
                continue;
            }
            for c in lo..=hi as usize {
                cells[r * g.w + c] = Cell::default()
            }
        }
    }
    // Tessellated curves sit up to one chord inside the true outline.
    let chord = if d.outline.iter().any(|l| l.len() > 4) {
        crate::board::outline::CHORD
    } else {
        0
    };
    let track_edge = d.edge + s.width / 2 + chord;
    let via_edge = d.edge + s.via / 2 + chord;
    for l in &d.outline {
        ensure!(!late(deadline), "native autoroute timeout");
        for (&a, &b) in l.iter().zip(l.iter().cycle().skip(1)) {
            let lo = [0, 1].map(|k| a[k].min(b[k]));
            let hi = [0, 1].map(|k| a[k].max(b[k]));
            for i in g.rect(lo, hi, track_edge.max(via_edge).max(STEP)) {
                let gap = seg(g.xy(i), a, b);
                if gap < track_edge as f64 || gap < STEP as f64 {
                    cells[i].track = [WALL; 8]
                }
                if gap < via_edge as f64 || gap < STEP as f64 {
                    cells[i].via = WALL
                }
            }
        }
    }
    for z in &d.keepouts {
        let a = [0, 1].map(|k| z.pts.iter().map(|v| v[k]).min().unwrap());
        let b = [0, 1].map(|k| z.pts.iter().map(|v| v[k]).max().unwrap());
        ensure!(z.pts.len() <= 1024, "keepout polygon too complex");
        for (j, i) in g.rect(a, b, s.via.max(s.width)).enumerate() {
            if j % 4096 == 0 {
                ensure!(!late(deadline), "native autoroute timeout")
            }
            let gap = polygon(g.xy(i), &z.pts);
            if gap < s.width / 2 + 6000 {
                for (l, layer) in cells[i].track.iter_mut().enumerate() {
                    if z.mask & (1 << l) != 0 {
                        *layer = WALL
                    }
                }
            }
            if gap < s.via / 2 + 6000 {
                cells[i].via = WALL
            }
        }
    }
    for p in &d.pads {
        ensure!(!late(deadline), "native autoroute timeout");
        let owner = ids.get(&p.net).copied().unwrap_or(WALL);
        let c = class(d, &p.net).clearance.max(s.clearance);
        let margin = s.width / 2 + c + 2500;
        let hole = s.via / 2 + c + 2500;
        for i in g.rect(p.lo, p.hi, hole.max(margin)) {
            let gap = distance(g.xy(i), p);
            let c = &mut cells[i];
            if gap < margin {
                for (l, layer) in c.track.iter_mut().enumerate() {
                    if p.mask & (1 << l) != 0 {
                        merge(layer, owner)
                    }
                }
            }
            if gap < hole {
                merge(
                    &mut c.via,
                    if p.plated || gap < s.via / 2 + 50000 {
                        WALL
                    } else {
                        owner
                    },
                )
            }
        }
    }
    // Reserve narrow escape channels along the long axis of fine pitch pads.
    for p in &d.pads {
        let Some(&net) = ids.get(&p.net) else {
            continue;
        };
        let size = [0, 1].map(|k| p.hi[k] - p.lo[k]);
        let k = usize::from(size[1] > size[0]);
        if p.plated || p.tilt.is_some() || size[1 - k] > 350_000 || size[k] < 2 * size[1 - k] {
            continue;
        }
        // Full-width channels at this pitch would close each other.
        if necks
            .iter()
            .any(|n| n.net == net && distance(g.xy(n.from), p) <= 0)
        {
            continue;
        }
        let cl = class(d, &p.net);
        let reach = (cl.width + s.width) / 2 + cl.clearance.max(s.clearance);
        let via_reach = (s.via + cl.width) / 2 + cl.clearance.max(s.clearance);
        let l = p.mask.trailing_zeros() as usize;
        for sign in [-1, 1] {
            let mut end = p.center;
            end[k] += sign * (size[k] / 2 + 500_000);
            let Some(at) = g.rect(end, end, STEP / 2).next() else {
                continue;
            };
            if !accepts(cells[at].track[l], net) {
                continue;
            }
            let start = [0, 1].map(|j| p.center[j].min(end[j]));
            let finish = [0, 1].map(|j| p.center[j].max(end[j]));
            for i in g.rect(start, finish, reach) {
                let q = g.xy(i);
                let gap2 = sq(q[0] - q[0].clamp(start[0], finish[0]))
                    + sq(q[1] - q[1].clamp(start[1], finish[1]));
                if gap2 < sq(reach) {
                    merge(&mut cells[i].track[l], net)
                }
                if gap2 < sq(via_reach) {
                    merge(&mut cells[i].via, net)
                }
            }
        }
    }
    let mut pins = vec![];
    for (index, p) in d.pads.iter().enumerate() {
        let Some(&net) = ids.get(&p.net) else {
            continue;
        };
        if !mine(net) {
            continue;
        }
        let mut sites = vec![];
        for (l, _) in LAYERS.iter().enumerate().take(g.layers) {
            if p.mask & (1 << l) == 0 {
                continue;
            }
            let best = g
                .rect(p.lo, p.hi, 0)
                .filter(|&i| accepts(cells[i].track[l], net) && distance(g.xy(i), p) <= 0)
                .min_by_key(|&i| {
                    let q = g.xy(i);
                    sq(q[0] - p.center[0]) + sq(q[1] - p.center[1])
                });
            if let Some(i) = best {
                sites.push(i + l * g.n)
            }
            for n in necks.iter().filter(|n| n.net == net && n.layer == l) {
                if distance(g.xy(n.from), p) <= 0 && accepts(cells[n.to].track[l], net) {
                    sites.push(n.to + l * g.n)
                }
            }
        }
        if sites.is_empty() {
            // Enclosed by other copper: this pad is reported as missed, and the
            // rest of the board is still routed.
            let l = p.mask.trailing_zeros() as usize;
            let i = g
                .rect(p.center, p.center, STEP)
                .next()
                .with_context(|| format!("{} is outside the board", p.terminal))?;
            sites.push(i + l * g.n);
        }
        pins.push(Pin {
            terminal: p.terminal.clone(),
            pad: Some(index),
            net,
            center: sites[0] % g.n,
            sites,
        });
    }
    Ok((cells, pins))
}

/// A short narrow piece from a pad whose neighbours are too close for a track
/// of the net's width, straight out to the first place where that width fits.
struct Neck {
    net: u16,
    /// Cells on the board plane, without the layer.
    from: usize,
    to: usize,
    layer: usize,
    width: i64,
    clearance: i64,
}
impl Neck {
    /// Keep other nets off a narrow piece that is in use.
    fn stamp(&self, g: &Grid, cells: &mut [Cell], s: Prof) {
        let c = self.clearance.max(s.clearance);
        let [a, b] = [g.xy(self.from.min(self.to)), g.xy(self.from.max(self.to))];
        let reach = (self.width + s.width) / 2 + c;
        let via = (self.width + s.via) / 2 + c;
        for i in g.rect(a, b, reach.max(via)) {
            let q = g.xy(i);
            let gap = sq(q[0] - q[0].clamp(a[0], b[0])) + sq(q[1] - q[1].clamp(a[1], b[1]));
            if gap < sq(reach) {
                merge(&mut cells[i].track[self.layer], self.net)
            }
            if gap < sq(via) {
                merge(&mut cells[i].via, self.net)
            }
        }
    }
}
fn necks(d: &Design, g: &Grid, ids: &BTreeMap<String, u16>) -> Vec<Neck> {
    const REACH: i64 = 3_000_000;
    let mut out = vec![];
    for p in &d.pads {
        let Some(&net) = ids.get(&p.net) else {
            continue;
        };
        if p.plated || p.tilt.is_some() || p.mask.count_ones() != 1 {
            continue;
        }
        let cl = class(d, &p.net);
        let near: Vec<&Land> = d
            .pads
            .iter()
            .filter(|q| {
                q.net != p.net
                    && q.mask & p.mask != 0
                    && (0..2).all(|k| q.lo[k] - REACH <= p.hi[k] && p.lo[k] - REACH <= q.hi[k])
            })
            .collect();
        // Room for half a track at a point, after clearance.
        let room = |at: Pt| {
            let pads = near
                .iter()
                .map(|q| distance(at, q) - cl.clearance.max(class(d, &q.net).clearance) - 2500)
                .min()
                .unwrap_or(i64::MAX);
            let areas = d
                .keepouts
                .iter()
                .filter(|z| z.mask & p.mask != 0)
                .map(|z| polygon(at, &z.pts) - 6000)
                .min()
                .unwrap_or(i64::MAX);
            pads.min(areas)
        };
        let Some(from) = g
            .rect(p.lo, p.hi, 0)
            .filter(|&i| distance(g.xy(i), p) <= 0)
            .min_by_key(|&i| {
                let q = g.xy(i);
                sq(q[0] - p.center[0]) + sq(q[1] - p.center[1])
            })
        else {
            continue;
        };
        let here = room(g.xy(from));
        let width = cl.width.min(2 * here.min(cl.width) / 10_000 * 10_000);
        if here >= cl.width / 2 || width < d.least {
            continue;
        }
        let long = usize::from(p.hi[1] - p.lo[1] > p.hi[0] - p.lo[0]);
        let stride = if long == 0 { 1 } else { g.w as isize };
        for sign in [-1, 1] {
            for step in 1..=(REACH / STEP) as isize {
                let to = from as isize + sign * step * stride;
                let same_line = long == 1 || to.div_euclid(g.w as isize) == (from / g.w) as isize;
                if to < 0 || to as usize >= g.n || !same_line {
                    break;
                }
                let free = room(g.xy(to as usize));
                if free < width / 2 {
                    break;
                }
                if free >= cl.width / 2 {
                    out.push(Neck {
                        net,
                        from,
                        to: to as usize,
                        layer: p.mask.trailing_zeros() as usize,
                        width,
                        clearance: cl.clearance,
                    });
                    break;
                }
            }
        }
    }
    out
}
fn links(g: &Grid, pins: &[Pin], fixed: &[Fixed], skip: &BTreeSet<u16>) -> Vec<Link> {
    let mut edges = vec![];
    for (a, p) in pins.iter().enumerate() {
        if skip.contains(&p.net) {
            continue;
        }
        for (b, q) in pins.iter().take(a).enumerate() {
            if p.net == q.net {
                edges.push(Link {
                    a,
                    b,
                    net: p.net,
                    length: g.metric(p.center, q.center),
                })
            }
        }
    }
    edges.sort_by_key(|e| e.length);
    let mut forest = Forest::new(pins);
    for leg in fixed {
        forest.join(leg.a, leg.b, &[])
    }
    edges.retain(|e| {
        if forest.root[e.a] == forest.root[e.b] {
            return false;
        }
        forest.join(e.a, e.b, &[]);
        true
    });
    edges
}

/// Exact attachment points of off-grid preserved copper, keyed by grid site.
type Snaps = BTreeMap<usize, Pt>;
fn emit(g: &Grid, out: &mut Copper, path: &[usize], name: &str, width: i64, snaps: &Snaps) {
    let mut start = 0;
    for end in 1..=path.len() {
        if end < path.len() && path[end] / g.n == path[start] / g.n {
            continue;
        }
        let line = &path[start..end];
        if line.len() > 1 {
            let mut points = vec![g.xy(line[0])];
            if start == 0
                && let Some(&p) = snaps.get(&line[0])
                && p != points[0]
            {
                points.insert(0, p)
            }
            for w in line.windows(3) {
                if w[0] + w[2] != 2 * w[1] {
                    points.push(g.xy(w[1]))
                }
            }
            points.push(g.xy(*line.last().unwrap()));
            if end == path.len()
                && let Some(&p) = snaps.get(line.last().unwrap())
                && Some(&p) != points.last()
            {
                points.push(p)
            }
            // Snapped ends can extend a straight run; drop interior collinear points.
            let mut k = 1;
            while k + 1 < points.len() {
                let [a, b, c] = [points[k - 1], points[k], points[k + 1]];
                let cross = i128::from(b[0] - a[0]) * i128::from(c[1] - b[1])
                    - i128::from(b[1] - a[1]) * i128::from(c[0] - b[0]);
                let dot = i128::from(b[0] - a[0]) * i128::from(c[0] - b[0])
                    + i128::from(b[1] - a[1]) * i128::from(c[1] - b[1]);
                if cross == 0 && dot >= 0 {
                    points.remove(k);
                } else {
                    k += 1
                }
            }
            for chunk in (0..points.len() - 1).step_by(255) {
                out.routes.push(Route {
                    points: points[chunk..points.len().min(chunk + 256)].to_vec(),
                    net: name.to_owned(),
                    width_nm: width,
                    layer: LAYERS[line[0] / g.n].into(),
                    vias: vec![],
                });
            }
        }
        if end < path.len() {
            out.vias.push((name.to_owned(), g.xy(path[end])))
        }
        start = end;
    }
}

/// Expand a KiCad 9/10 two-layer design on the draft copy only. Never
/// infer dielectric properties or silently discard a specified stackup.
pub fn expand_stack(board: &str, count: usize) -> Result<String> {
    ensure!(
        matches!(count, 2 | 4 | 6 | 8),
        "select 2, 4, 6 or 8 copper layers"
    );
    let b = root(board)?;
    let layers = b.all("layers").next().context("missing layers")?;
    let cu: Vec<_> = layers
        .kids
        .iter()
        .filter(|l| l.arg(1).ends_with(".Cu"))
        .collect();
    if cu.len() == count {
        return Ok(board.into());
    }
    ensure!(
        cu.len() == 2
            && cu[0].arg(1) == "F.Cu"
            && cu[1].arg(1) == "B.Cu"
            && cu[1].tag() == "2"
            && !b.all("setup").any(|s| s.all("stackup").next().is_some()),
        "only an implicit two-layer stack can be expanded"
    );
    let mut extra = String::new();
    for i in 1..=count - 2 {
        let id = 2 * i + 2;
        ensure!(
            !layers.kids.iter().any(|l| l.tag() == id.to_string()),
            "layer ID conflict"
        );
        extra += &format!("({id} \"In{i}.Cu\" signal) ");
    }
    let mut text = board.to_owned();
    text.insert_str(cu[1].r.start, &extra);
    Ok(text)
}
pub fn route(
    board: &str,
    settings: &Value,
    width_nm: Option<i64>,
    passes: u32,
    timeout: Duration,
) -> Result<(Copper, Value)> {
    constrained(
        board,
        settings,
        width_nm,
        passes,
        timeout,
        &Constraints::default(),
    )
}
/// Fails when nothing could be routed.
fn some(copper: &Copper) -> Result<()> {
    ensure!(
        !copper.routes.is_empty() || !copper.vias.is_empty() || !copper.zones.is_empty(),
        "no routes found"
    );
    Ok(())
}
pub fn constrained(
    board: &str,
    settings: &Value,
    width_nm: Option<i64>,
    passes: u32,
    timeout: Duration,
    rules: &Constraints,
) -> Result<(Copper, Value)> {
    let done = solve(board, settings, width_nm, passes, timeout, rules)?;
    some(&done.0)?;
    Ok(done)
}
/// A board on the routing grid, with everything that is fixed marked in it.
struct Setup {
    d: Design,
    g: Grid,
    /// Nets with two pads or more. Net number 1 is the first name.
    names: Vec<String>,
    ids: BTreeMap<String, u16>,
    /// One occupancy plane per distinct class profile.
    profiles: Vec<Prof>,
    plane: Vec<usize>,
    necks: Vec<Neck>,
    base: Planes,
    /// All pads, and the terminals that are left to connect.
    pads: Vec<Pin>,
    pins: Vec<Pin>,
    kept: existing::Kept,
}
/// The class of each net number. Number 0 is the Default class.
fn net_classes<'a>(d: &'a Design, names: &[String]) -> Vec<&'a specctra::Class> {
    std::iter::once(&d.classes[0])
        .chain(names.iter().map(|n| class(d, n)))
        .collect()
}
fn setup(board: &str, settings: &Value, width_nm: Option<i64>, deadline: Instant) -> Result<Setup> {
    let d = specctra::geometry::<false>(board, settings, width_nm)
        .context("unsupported_for_autoroute")?;
    let [w, h] = [0, 1].map(|k| ((d.high[k] - d.low[k]) / STEP + 1) as usize);
    ensure!(
        w >= 3
            && h >= 3
            && w * h * d.layer_count <= 20_000_000
            && d.pads.len() <= 2048
            && d.edge >= 0
            && d.width <= d.via,
        "unsupported routing grid or dimensions"
    );
    let g = Grid {
        layers: d.layer_count,
        w,
        n: w * h,
        origin: d.low,
    };
    let mut counts = BTreeMap::new();
    for p in &d.pads {
        if !p.net.is_empty() {
            *counts.entry(p.net.clone()).or_insert(0) += 1
        }
    }
    let names: Vec<String> = counts
        .into_iter()
        .filter_map(|(name, count)| (count > 1).then_some(name))
        .collect();
    let ids: BTreeMap<String, u16> = names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.clone(), i as u16 + 1))
        .collect();
    // A route is stamped into every plane with the exact clearance between its
    // class and that plane's.
    let mut profiles: Vec<Prof> = vec![];
    let plane: Vec<usize> = net_classes(&d, &names)
        .iter()
        .map(|c| {
            let p = Prof {
                width: c.width,
                via: c.via,
                clearance: c.clearance,
            };
            profiles.iter().position(|q| *q == p).unwrap_or_else(|| {
                profiles.push(p);
                profiles.len() - 1
            })
        })
        .collect();
    ensure!(
        g.n * profiles.len() <= 32_000_000,
        "board too large for {} distinct net class profiles",
        profiles.len()
    );
    let necks = necks(&d, &g, &ids);
    let mut base: Planes = vec![];
    let mut pins: Vec<Pin> = vec![];
    for (k, &prof) in profiles.iter().enumerate() {
        let mine = |net: u16| plane[net as usize] == k;
        let (cells, found) = obstacles(&d, &g, &ids, prof, &mine, &necks, deadline)?;
        base.push(cells);
        pins.extend(found);
    }
    pins.sort_by_key(|p| p.pad);
    let pads = pins.clone();
    let kept = existing::reserve(
        board, &d, &g, &mut base, &profiles, &plane, &mut pins, &ids, deadline,
    )?;
    Ok(Setup {
        d,
        g,
        names,
        ids,
        profiles,
        plane,
        necks,
        base,
        pads,
        pins,
        kept,
    })
}
/// Like `constrained`, but an empty result with its report is no error.
fn solve(
    board: &str,
    settings: &Value,
    width_nm: Option<i64>,
    passes: u32,
    timeout: Duration,
    rules: &Constraints,
) -> Result<(Copper, Value)> {
    ensure!(
        (1..=100).contains(&passes) && timeout <= Duration::from_secs(600),
        "invalid routing limits"
    );
    let begin = Instant::now();
    let deadline = begin + timeout;
    let Setup {
        d,
        g,
        names,
        ids,
        profiles,
        plane,
        necks,
        mut base,
        pads,
        pins,
        kept,
    } = setup(board, settings, width_nm, deadline)?;
    let d = &d;
    let net_class = net_classes(d, &names);
    // brushes[stamping profile][plane]: trace and via exclusion kernels.
    let brushes: Vec<Vec<(Brush, Brush)>> = profiles
        .iter()
        .map(|b| {
            profiles
                .iter()
                .map(|s| {
                    let c = b.clearance.max(s.clearance);
                    (
                        Brush::new(
                            &g,
                            (b.width + s.width) / 2 + c,
                            (b.width + s.via) / 2 + c + 1500,
                        ),
                        Brush::new(
                            &g,
                            (b.via + s.width) / 2 + c + 1500,
                            (b.via + s.via) / 2 + c,
                        ),
                    )
                })
                .collect()
        })
        .collect();
    let mut search = Search::new(g.n * g.layers, deadline);
    let mut neck_at = BTreeMap::<usize, Vec<&Neck>>::new();
    for n in &necks {
        neck_at.entry(n.to + n.layer * g.n).or_default().push(n);
    }
    let stamp_one = |cells: &mut [Cell], k: usize, net: u16, path: &[usize]| {
        let (trace, via) = &brushes[plane[net as usize]][k];
        for (j, &i) in path.iter().enumerate() {
            if j > 0 && path[j - 1] / g.n != i / g.n {
                via.stamp(cells, i % g.n, None, net)
            } else {
                trace.stamp(cells, i % g.n, Some(i / g.n), net)
            }
        }
        for end in path.first().into_iter().chain(path.last()) {
            for n in neck_at.get(end).into_iter().flatten() {
                n.stamp(&g, cells, profiles[k])
            }
        }
    };
    let stamp = |cells: &mut [Vec<Cell>], net: u16, path: &[usize]| {
        for (k, c) in cells.iter_mut().enumerate() {
            stamp_one(c, k, net, path)
        }
    };
    let plan = planes::Planner {
        g: &g,
        d,
        ids: &ids,
        names: &names,
        pads: &pads,
        reached: &kept.reached,
    }
    .plan(rules, &mut base)?;
    let (fixed, constraints) = Planner {
        g: &g,
        d,
        pins: &pins,
        names: &names,
        cells: &mut base,
        plane: &plane,
        search: &mut search,
        stamp: &stamp,
        stamp_one: &stamp_one,
    }
    .prepare(rules)?;
    let mut edges = links(&g, &pins, &fixed, &plan.nets);
    let fans = &plan.fans;
    ensure!(
        !edges.is_empty() || !fixed.is_empty() || !fans.is_empty(),
        "no nets to route"
    );
    // Jobs are links, then plane fanouts. Fanouts start first; a link that
    // fails gains priority and claims its channel before them next pass.
    let jobs = edges.len() + fans.len();
    let total = jobs + fixed.len();
    let mut order: Vec<_> = (edges.len()..jobs).chain(0..edges.len()).collect();
    let mut best = None;
    let mut score = (usize::MAX, 0);
    let mut history = vec![];
    let mut priority = vec![0; jobs];
    let mut found = 0;
    // Time that is left when a search has to stop. What is routed by then counts.
    search.deadline = begin + timeout / 2;
    'pass: for pass in 0..passes + FEWER {
        let complete = score.0 == 0;
        if if complete {
            score.1 == 0 || begin.elapsed() > timeout / 8
        } else {
            // Whole passes that stopped getting better leave the rest of the
            // time to the search that can move single tracks.
            pass >= passes || pass >= found + STALE
        } {
            break;
        }
        search.via_cost = match pass {
            _ if complete => [VIA, VIA / 2, VIA / 3][pass as usize % 3],
            _ if pass + 1 == passes => VIA_LAST,
            0 => VIA,
            1 => VIA / 2,
            _ => VIA_LAST,
        };
        let mut cells = base.clone();
        let mut forest = Forest::new(&pins);
        for leg in &fixed {
            forest.join(leg.a, leg.b, &[])
        }
        let mut paths = vec![vec![]; jobs];
        let mut missed = vec![];
        for (done, &index) in order.iter().enumerate() {
            match score.0 {
                0 => watch::show("Looking for fewer vias", 0, total),
                // Nothing is known before the end of the first pass.
                usize::MAX => watch::show("Routing", jobs - done + missed.len(), total),
                open => watch::show("Routing", open, total),
            }
            if index >= edges.len() {
                let f = &fans[index - edges.len()];
                let path = f.route(&g, &cells[plane[f.net as usize]], &mut search);
                if path.is_err() && best.is_some() {
                    break 'pass;
                }
                if let Some(path) = path? {
                    stamp(&mut cells, f.net, &path);
                    paths[index] = path;
                } else {
                    priority[index] += 1;
                    missed.push(json!({"net":names[f.net as usize - 1],"from":f.center,"kind":"plane_fanout"}));
                }
                continue;
            }
            let e = &edges[index];
            let (a, b) = (forest.root[e.a], forest.root[e.b]);
            let name = &names[e.net as usize - 1];
            let path = search.find(
                &g,
                &cells[plane[e.net as usize]],
                e.net,
                &forest.sites[a],
                &forest.sites[b],
                if complete { 11 } else { 13 + pass % 3 },
            );
            if path.is_err() && best.is_some() {
                break 'pass;
            }
            if let Some(path) = path? {
                stamp(&mut cells, e.net, &path);
                forest.join(e.a, e.b, &path);
                paths[index] = path;
            } else {
                priority[index] += 1;
                missed.push(
                    json!({"net":name,"from":g.xy(pins[e.a].center),"to":g.xy(pins[e.b].center)}),
                );
            }
        }
        if !complete {
            history.push(missed.len());
        }
        let changes = |p: &Vec<usize>| p.windows(2).filter(|w| w[0] / g.n != w[1] / g.n).count();
        // A link that needed vias goes earlier next time, while there is room.
        for (i, path) in paths.iter().enumerate().take(edges.len()) {
            priority[i] += usize::from(changes(path) > 0 && missed.is_empty());
        }
        let reached = (missed.len(), paths.iter().map(changes).sum());
        if reached < score {
            if reached.0 < score.0 {
                found = pass
            }
            score = reached;
            best = Some((paths, missed));
        }
        // Rip up the whole pass. Give failed escapes first choice of channels.
        order.sort_by_key(|&i| {
            let fan = i >= edges.len();
            (
                Reverse(priority[i]),
                !fan,
                if fan { 0 } else { edges[i].length },
            )
        });
    }
    let (mut paths, mut missed) = best.context("no routing pass")?;
    let fan_paths = paths.split_off(edges.len());
    let mut rescued = Value::Null;
    if missed.iter().any(|m| m["kind"].is_null()) {
        let mut hard = base.clone();
        for (f, p) in fans.iter().zip(&fan_paths) {
            stamp(&mut hard, f.net, p)
        }
        let necks = |path: &[usize]| -> Vec<usize> {
            path.first()
                .into_iter()
                .chain(path.last())
                .flat_map(|end| neck_at.get(end).into_iter().flatten())
                .flat_map(|n| {
                    let l = n.layer * g.n;
                    g.rect(g.xy(n.from.min(n.to)), g.xy(n.from.max(n.to)), 0)
                        .map(move |i| i + l)
                })
                .collect()
        };
        let widest = profiles.iter().map(|p| p.width.max(p.via) + p.clearance);
        let widest = (widest.max().unwrap() + 1500) / STEP + 2;
        // Half of the threads, and only while memory stays modest.
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let threads = if g.n * profiles.len() > 6_000_000 {
            1
        } else {
            threads / 2
        };
        let until = begin + timeout * 4 / 5;
        watch::show("Making room", score.0, total);
        let done = rescue::Rescue {
            g: &g,
            pins: &pins,
            fixed: &fixed,
            plane: &plane,
            hard: &hard,
            stamp_one: &stamp_one,
            necks: &necks,
            reach: (widest as usize).div_ceil(rescue::TILE),
            total,
            planes_open: missed.iter().filter(|m| !m["kind"].is_null()).count(),
        }
        .best(threads, &mut edges, &mut paths, until);
        rescued = json!({"open_before":done.before,"open_after":done.after,"searches":done.searches,"taken_up":done.taken_up,"elapsed_ms":done.elapsed_ms});
        missed.retain(|m| !m["kind"].is_null());
        for (e, _) in edges.iter().zip(&paths).filter(|(_, p)| p.is_empty()) {
            missed.push(json!({"net":names[e.net as usize - 1],"from":g.xy(pins[e.a].center),"to":g.xy(pins[e.b].center)}));
        }
        score.0 = missed.len();
    }
    watch::show("Looking for fewer vias", score.0, total);
    search.deadline = deadline;
    let cost = |path: &[usize]| {
        let mut total = 0_u64;
        let mut vias = 0;
        for pair in path.windows(2) {
            if pair[0] / g.n != pair[1] / g.n {
                total += u64::from(VIA);
                vias += 1
            } else {
                total += u64::from(g.metric(pair[0], pair[1]))
            }
        }
        total += path.windows(3).filter(|w| w[0] + w[2] != 2 * w[1]).count() as u64 * 20;
        (total, vias)
    };
    let initial_vias: usize = paths
        .iter()
        .map(|p| cost(p).1)
        .chain(fixed.iter().map(|f| cost(&f.path).1))
        .sum();
    // Rebuild a single tree against all other fixed trees. A failed or more
    // expensive alternative never displaces a completed route.
    let mut improvements = 0;
    search.via_cost = VIA;
    // A net can get simpler once another one has moved out of its way.
    let refine_until = if rescued.is_null() {
        timeout / 2
    } else {
        timeout * 9 / 10
    };
    for _ in 0..if score.0 == 0 || !rescued.is_null() {
        3
    } else {
        0
    } {
        let before = improvements;
        'net: for net in 1..=names.len() as u16 {
            // A finished board is worth more than a shorter one.
            if begin.elapsed() > refine_until || watch::stopped() {
                break;
            }
            let indices: Vec<_> = order
                .iter()
                .copied()
                .filter(|&i| i < edges.len() && edges[i].net == net)
                .collect();
            if !indices.iter().any(|&i| cost(&paths[i]).1 > 0)
                || indices.iter().any(|&i| paths[i].is_empty())
            {
                continue;
            }
            // Only this net's plane is searched during its rebuild.
            let k = plane[net as usize];
            let mut cells = base[k].clone();
            for (i, p) in paths.iter().enumerate() {
                if edges[i].net != net {
                    stamp_one(&mut cells, k, edges[i].net, p)
                }
            }
            for (f, p) in fans.iter().zip(&fan_paths) {
                stamp_one(&mut cells, k, f.net, p)
            }
            let mut forest = Forest::new(&pins);
            for leg in &fixed {
                forest.join(leg.a, leg.b, &[])
            }
            let mut replacements = vec![];
            let (mut old, mut new) = (0, 0);
            for i in indices {
                let e = &edges[i];
                let (a, b) = (forest.root[e.a], forest.root[e.b]);
                let found = search.find(&g, &cells, net, &forest.sites[a], &forest.sites[b], 11);
                let Ok(Some(path)) = found else {
                    continue 'net;
                };
                stamp_one(&mut cells, k, net, &path);
                forest.join(e.a, e.b, &path);
                old += cost(&paths[i]).0;
                new += cost(&path).0;
                replacements.push((i, path));
            }
            if new < old {
                for (i, path) in replacements {
                    paths[i] = path
                }
                improvements += 1;
            }
        }
        if improvements == before {
            break;
        }
    }
    let mut out = Copper {
        routes: vec![],
        vias: vec![],
        widened: 0,
        via: d.classes[0].via,
        drill: d.classes[0].drill,
        via_sizes: BTreeMap::new(),
        zones: plan.zones.clone(),
    };
    let net_name = |net: u16| &names[net as usize - 1];
    // A narrow piece is drawn where a track starts or ends at its outer end.
    let ends: BTreeSet<usize> = fixed
        .iter()
        .map(|f| &f.path)
        .chain(&fan_paths)
        .chain(&paths)
        .filter(|p| !p.is_empty())
        .flat_map(|p| [p[0], p[p.len() - 1]])
        .collect();
    let mut narrowed = 0;
    for n in &necks {
        if ends.contains(&(n.to + n.layer * g.n)) {
            narrowed += 1;
            out.routes.push(Route {
                points: vec![g.xy(n.from), g.xy(n.to)],
                net: net_name(n.net).clone(),
                width_nm: n.width,
                layer: LAYERS[n.layer].into(),
                vias: vec![],
            });
        }
    }
    for leg in fixed {
        let net = pins[leg.a].net;
        emit(
            &g,
            &mut out,
            &leg.path,
            net_name(net),
            net_class[net as usize].width,
            &kept.snaps,
        );
    }
    for (f, path) in fans.iter().zip(&fan_paths) {
        if !path.is_empty() {
            let w = net_class[f.net as usize].width;
            emit(&g, &mut out, path, net_name(f.net), w, &kept.snaps);
        }
    }
    for (e, path) in edges.iter().zip(paths) {
        emit(
            &g,
            &mut out,
            &path,
            net_name(e.net),
            net_class[e.net as usize].width,
            &kept.snaps,
        );
    }
    for (name, _) in &out.vias {
        let c = class(d, name);
        if [c.via, c.drill] != [out.via, out.drill] {
            out.via_sizes.insert(name.clone(), [c.via, c.drill]);
        }
    }
    let layer_segments: BTreeMap<_, _> = LAYERS[..g.layers]
        .iter()
        .map(|&l| {
            (
                l,
                out.routes
                    .iter()
                    .filter(|r| r.layer == l)
                    .map(|r| r.points.len() - 1)
                    .sum::<usize>(),
            )
        })
        .collect();
    let mut class_nets = BTreeMap::<&str, usize>::new();
    for n in &names {
        *class_nets.entry(class(d, n).name.as_str()).or_default() += 1;
    }
    let classes: Vec<_> = d
        .classes
        .iter()
        .map(|c| json!({"name":c.name,"track_width_nm":c.width,"clearance_nm":c.clearance,"via_diameter_nm":c.via,"via_drill_nm":c.drill,"routed_nets":class_nets.get(c.name.as_str()).copied().unwrap_or(0)}))
        .collect();
    let outline = json!({"loops":d.outline.len(),"cutouts":d.outline.len()-1,"vertices":d.outline.iter().map(Vec::len).sum::<usize>(),"rectangular":d.outline.len()==1&&d.outline[0].len()==4});
    let report = json!({"preserved":kept.report,"constraints":constraints,"planes":plan.report(&fan_paths.iter().map(|p| !p.is_empty()).collect::<Vec<_>>()),"net_classes":classes,"outline":outline,"layer_segments":layer_segments,"backend":"native-rust","grid_nm":STEP,"elapsed_ms":begin.elapsed().as_millis(),"passes_limit":passes,"misses_per_pass":history,"rescue":rescued,"missed":missed,"access_windows":d.access_windows,"narrowed_at_pads":narrowed,"segments":out.routes.iter().map(|r|r.points.len()-1).sum::<usize>(),"vias":out.vias.len(),"initial_vias":initial_vias,"optimized_nets":improvements});
    Ok((out, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    const BOARD: &str = r#"(kicad_pcb (version 20241229)(layers (0 "F.Cu" signal)(2 "B.Cu" signal))
        (gr_rect(start 0 0)(end 14 8)(layer "Edge.Cuts"))(net 1 "Signal")
        (footprint "Connector"(layer "F.Cu")(at 2 4)
        (pad "1" smd rect(at 0 0)(size 1 1)(layers "F.Cu")(net 1 "Signal"))
        (pad "2" smd rect(at 10 0)(size 1 1)(layers "F.Cu")(net 1 "Signal"))))"#;
    fn barrier(layers: &str) -> String {
        format!(
            "{}(zone (layers {layers})(keepout(tracks not_allowed)(vias not_allowed))(polygon(pts(xy 6 0)(xy 8 0)(xy 8 8)(xy 6 8)))))",
            BOARD.strip_suffix(')').unwrap()
        )
    }
    fn run(input: &str) -> Result<(Copper, Value)> {
        route(input, &Value::Null, None, 3, Duration::from_secs(4))
    }
    #[test]
    fn routes_parts_on_the_back_and_at_any_angle() {
        // The second pad sits on the back, in a part turned by 30 degrees.
        let b = r#"(kicad_pcb (version 20241229)(layers (0 "F.Cu" signal)(2 "B.Cu" signal))
            (gr_rect(start 0 0)(end 14 8)(layer "Edge.Cuts"))(net 1 "Signal")
            (footprint "A"(layer "F.Cu")(at 2 4)
            (pad "1" smd rect(at 0 0)(size 1 1)(layers "F.Cu")(net 1 "Signal")))
            (footprint "B"(layer "B.Cu")(at 10 4 30)
            (pad "1" smd rect(at 1 0 30)(size 2 0.4)(layers "B.Cu")(net 1 "Signal"))))"#;
        let (c, _) = run(b).unwrap();
        assert_eq!(c.vias.len(), 1);
        let end = c
            .routes
            .iter()
            .filter(|r| r.layer == "B.Cu")
            .flat_map(|r| [r.points[0], *r.points.last().unwrap()])
            .map(|p| {
                let q = crate::board::turned([p[0] - 10_866_025, p[1] - 3_500_000], -30.);
                q[0].abs().max(5 * q[1].abs())
            })
            .min()
            .unwrap();
        assert!(end <= 1_000_000, "ends {end} nm from the pad");
    }
    #[test]
    fn narrows_tracks_at_fine_pitch_pads() {
        let pad = |n: usize, x: f64, y: f64| {
            format!(
                r#"(pad "{n}" smd rect(at {x} {y})(size 0.3 1.2)(layers "F.Cu")(net {n} "N{n}"))"#
            )
        };
        let row = |y: f64, from: usize| -> String {
            (0..3).map(|i| pad(from + i, i as f64 * 0.5, y)).collect()
        };
        let far: String = (0..3)
            .map(|i| pad(1 + i, i as f64 * 3. - 2.5, 8.))
            .collect();
        let b = format!(
            r#"(kicad_pcb (version 20241229)(layers (0 "F.Cu" signal)(2 "B.Cu" signal))
            (gr_rect(start 0 0)(end 14 14)(layer "Edge.Cuts"))(net 1 "N1")(net 2 "N2")(net 3 "N3")
            (footprint "IC"(layer "F.Cu")(at 6 2){}{far}))"#,
            row(0., 1)
        );
        let settings = json!({"net_settings":{"classes":[{"name":"Default","track_width":0.6,"clearance":0.15,"via_diameter":0.8,"via_drill":0.4}]}});
        let (c, report) = route(&b, &settings, None, 6, Duration::from_secs(8)).unwrap();
        assert_eq!(report["missed"].as_array().unwrap().len(), 0, "{report}");
        assert!(
            report["narrowed_at_pads"].as_u64().unwrap() >= 1,
            "{report}"
        );
        assert!(
            c.routes
                .iter()
                .any(|r| r.width_nm < 600_000 && r.width_nm >= 150_000)
        );
        assert!(c.routes.iter().any(|r| r.width_nm == 600_000));
    }
    #[test]
    fn inner_layer_crossing() {
        for count in [4, 6, 8] {
            let b = expand_stack(&barrier("F.Cu B.Cu"), count).unwrap();
            let (c, report) = run(&b).unwrap();
            assert_eq!(c.vias.len(), 2);
            assert!(c.routes.iter().any(|r| r.layer.starts_with("In")));
            assert_eq!(report["layer_segments"].as_object().unwrap().len(), count);
            assert!(expand_stack(&b, 2).is_err());
        }
        assert!(expand_stack(BOARD, 3).is_err());
    }
    fn with_rules(board: &str, rules: Value) -> Result<(Copper, Value)> {
        constrained(
            board,
            &Value::Null,
            None,
            3,
            Duration::from_secs(4),
            &serde_json::from_value(rules)?,
        )
    }
    #[test]
    fn tune_or_reject() {
        let job = |target: i64| json!({"lengths":[{"net":"Signal","target_nm":target,"tolerance_nm":50000}]});
        let (_, r) = with_rules(BOARD, job(12000000)).unwrap();
        let n = r["constraints"]["lengths"][0]["length_nm"]
            .as_i64()
            .unwrap();
        assert!(n.abs_diff(12000000) <= 50000);
        assert!(with_rules(BOARD, job(8000000)).is_err());
        assert!(with_rules(BOARD, job(50000000)).is_err());
    }
    #[test]
    fn paired_trunk_and_endpoint_validation() {
        let b = BOARD
            .replace("14 8", "45 20")
            .replace("(at 2 4)", r#"(property "Reference" "J")(at 5 7)"#)
            .replace("(at 10 0)", "(at 30 0)")
            .replace("(footprint", r#"(net 2 "Other")(footprint"#);
        let b = format!(
            r#"{}(pad "3" smd rect(at 0 2)(size 1 1)(layers "F.Cu")(net 2 "Other"))(pad "4" smd rect(at 30 2)(size 1 1)(layers "F.Cu")(net 2 "Other"))))"#,
            &b[..b.len() - 2]
        );
        let job = |end: &str| json!({"pairs":[{"positive":["J.1","J.2"],"negative":["J.3",end],"layer":"B.Cu","gap_nm":350000,"max_skew_nm":50000,"target_nm":32000000}]});
        assert!(with_rules(&b, job("J.1")).is_err());
        assert!(with_rules(&b, job("J.5")).is_err());
        let (c, r) = with_rules(&b, job("J.4")).unwrap();
        assert_eq!(c.vias.len(), 4);
        let pair = &r["constraints"]["pairs"][0];
        assert_eq!(pair["straight_gap_nm"], 350000);
        assert!(pair["skew_nm"].as_i64().unwrap() <= 50000);
    }
    #[test]
    fn repair_at_exact_trace_clearance() {
        let b = format!(
            r#"{}(net 2 "Rail")
            (footprint "Header"(layer "F.Cu")(at 2 5)
            (pad "3" smd rect(at 0 0)(size 0.4 0.4)(layers "F.Cu")(net 2 "Rail"))
            (pad "4" smd rect(at 10 0)(size 0.4 0.4)(layers "F.Cu")(net 2 "Rail")))
            (segment(start 2 5)(end 12 5)(width 0.25)(layer "F.Cu")(net 2))
            (segment(start 2 4)(end 4 4)(width 0.25)(layer "F.Cu")(net 1))
            (segment(start 4 4)(end 4.55 4.55)(width 0.25)(layer "F.Cu")(net 1))
            (segment(start 9.45 4.55)(end 10 4)(width 0.25)(layer "F.Cu")(net 1))
            (segment(start 10 4)(end 12 4)(width 0.25)(layer "F.Cu")(net 1)))"#,
            &BOARD[..BOARD.len() - 1]
        );
        let (c, _) = run(&b).unwrap();
        assert_eq!(c.routes.len(), 1);
        let mut points = c.routes[0].points.clone();
        points.sort();
        assert_eq!(points, [[4550000, 4550000], [9450000, 4550000]]);
    }
    #[test]
    fn preserves_existing_through_connections() {
        let b = format!(
            r#"{}(segment(start 2 4)(end 5 4)(width 0.25)(layer "F.Cu")(net 1))
            (via(at 5 4)(size 0.6)(drill 0.3)(layers "F.Cu" "B.Cu")(net 1))
            (segment(start 5 4)(end 10 4)(width 0.25)(layer "B.Cu")(net 1))
            (via(at 10 4)(size 0.6)(drill 0.3)(layers "F.Cu" "B.Cu")(net 1)))"#,
            &BOARD[..BOARD.len() - 1]
        );
        let (c, report) = run(&b).unwrap();
        assert_eq!(report["preserved"]["segments"], 2);
        assert_eq!(report["preserved"]["vias"], 2);
        assert_eq!(report["preserved"]["off_grid"], 0);
        assert_eq!(c.routes.len(), 1);
        assert!(c.vias.is_empty());
        let mut points = c.routes[0].points.clone();
        points.sort();
        assert_eq!(points, [[10000000, 4000000], [12000000, 4000000]]);
        // An end 10 um inside the via still joins it; nothing new is needed there.
        let (c, report) = run(&b.replace("end 5 4", "end 5.01 4")).unwrap();
        assert_eq!(report["preserved"]["off_grid"], 1);
        assert_eq!(c.routes.len(), 1);
        assert!(run(&b.replace("via(at", "via blind (at")).is_ok());
        assert!(
            with_rules(
                &b,
                json!({"lengths":[{"net":"Signal","target_nm":12000000,"tolerance_nm":50000}]})
            )
            .is_err()
        );
    }
    #[test]
    fn a_long_way_round_beats_two_vias() -> Result<()> {
        // The front is blocked but for one end, 3 mm away.
        let open = barrier("\"F.Cu\"").replace("(xy 8 8)(xy 6 8)", "(xy 8 6)(xy 6 6)");
        let (_, report) = run(&open)?;
        assert_eq!(report["vias"], 0, "{report}");
        Ok(())
    }
    #[test]
    fn direct_and_deterministic() {
        let (c, report) = run(BOARD).unwrap();
        assert_eq!(report["backend"], "native-rust");
        assert_eq!(report["segments"], 1);
        assert!(c.vias.is_empty());
        assert_eq!(c.routes[0].points, run(BOARD).unwrap().0.routes[0].points);
        assert!(
            specctra::geometry::<false>(BOARD, &Value::Null, None)
                .unwrap()
                .dsn
                .is_empty()
        );
    }
    #[test]
    fn vias_and_keepouts() {
        let (c, _) = run(&barrier("F.Cu")).unwrap();
        assert_eq!(c.vias.len(), 2);
        assert_eq!(
            c.routes
                .iter()
                .map(|r| r.layer.as_str())
                .collect::<Vec<_>>(),
            ["F.Cu", "B.Cu", "F.Cu"]
        );
        for (_, p) in c.vias {
            assert!(p[0] < 5_750_000 || p[0] > 8_250_000)
        }
        assert!(run(&barrier("F.Cu B.Cu")).is_err());
    }
    #[test]
    fn routes_around_foreign_pad() {
        let board=BOARD.replace("(footprint",r#"(net 2 "Other")(footprint "Block" (layer "F.Cu")(at 7 4)(pad "1" smd rect(at 0 0)(size 2 1)(layers "F.Cu")(net 2 "Other")))(footprint"#);
        let (c, report) = run(&board).unwrap();
        assert!(report["segments"].as_u64().unwrap() >= 3);
        assert!(
            c.routes
                .iter()
                .flat_map(|r| &r.points)
                .any(|p| p[1].abs_diff(4_000_000) >= 825000)
        );
        assert!(c.vias.is_empty());
    }
    #[test]
    fn rejects_invalid_requests() {
        assert!(route(BOARD, &Value::Null, None, 0, Duration::from_secs(1)).is_err());
        assert!(route(BOARD, &Value::Null, None, 2, Duration::ZERO).is_err());
        assert!(run(&BOARD.replace("(net 1 \"Signal\")", "(via)(net 1 \"Signal\")")).is_err());
        assert!(run(&BOARD.replace("14 8", "1000 1000")).is_err());
    }

    fn gap_to_box(p: Pt, lo: Pt, hi: Pt) -> f64 {
        let [dx, dy] = [0, 1].map(|k| (lo[k] - p[k]).max(p[k] - hi[k]).max(0) as f64);
        dx.hypot(dy)
    }
    fn samples(c: &Copper, net: &str) -> Vec<Pt> {
        let mut v = vec![];
        for r in c.routes.iter().filter(|r| r.net == net) {
            for w in r.points.windows(2) {
                for k in 0..=20 {
                    v.push([0, 1].map(|j| w[0][j] + (w[1][j] - w[0][j]) * k / 20));
                }
            }
        }
        v
    }
    #[test]
    fn net_class_width_clearance_and_vias() {
        let settings = json!({"net_settings":{"classes":[{"name":"Default"},
            {"name":"Power","track_width":0.5,"clearance":0.3,"via_diameter":0.8,"via_drill":0.4}],
            "netclass_patterns":[{"netclass":"Power","pattern":"Sig*"}]}});
        let board = BOARD.replace("14 8", "14 10").replace("(footprint",r#"(net 2 "Other")(footprint "Block" (layer "F.Cu")(at 7 4)(pad "1" smd rect(at 0 0)(size 2 1)(layers "F.Cu")(net 2 "Other"))(pad "2" smd rect(at 0 4)(size 0.5 0.5)(layers "F.Cu")(net 2 "Other")))(footprint"#);
        let (c, report) = route(&board, &settings, None, 3, Duration::from_secs(4)).unwrap();
        assert!(
            c.routes
                .iter()
                .filter(|r| r.net == "Signal")
                .all(|r| r.width_nm == 500_000)
        );
        assert!(
            c.routes
                .iter()
                .filter(|r| r.net == "Other")
                .all(|r| r.width_nm == 250_000)
        );
        assert_eq!(report["net_classes"][1]["routed_nets"], 1);
        for p in samples(&c, "Signal") {
            assert!(
                gap_to_box(p, [6_000_000, 3_500_000], [8_000_000, 4_500_000]) >= 550_000.0 - 1.0,
                "{p:?}"
            );
        }
        let (c, _) = route(&barrier("F.Cu"), &settings, None, 3, Duration::from_secs(4)).unwrap();
        assert_eq!(c.vias.len(), 2);
        assert_eq!(c.via_sizes["Signal"], [800_000, 400_000]);
        let text = c.with_vias(&barrier("F.Cu"), || Ok("id".into())).unwrap();
        assert!(text.contains("(size 0.800000) (drill 0.400000)"));
    }
    #[test]
    fn routes_inside_arbitrary_outline() {
        let outline = r#"(gr_line (start 1 0) (end 13 0) (layer "Edge.Cuts"))
            (gr_arc (start 13 0) (mid 13.707107 0.292893) (end 14 1) (layer "Edge.Cuts"))
            (gr_line (start 14 1) (end 14 8) (layer "Edge.Cuts"))
            (gr_line (start 14 8) (end 0 8) (layer "Edge.Cuts"))
            (gr_line (start 0 8) (end 0 1) (layer "Edge.Cuts"))
            (gr_arc (start 0 1) (mid 0.292893 0.292893) (end 1 0) (layer "Edge.Cuts"))
            (gr_circle (center 7 4) (end 8.5 4) (layer "Edge.Cuts"))"#;
        let board = BOARD.replace(
            r#"(gr_rect(start 0 0)(end 14 8)(layer "Edge.Cuts"))"#,
            outline,
        );
        let (c, report) = run(&board).unwrap();
        assert_eq!(report["outline"]["cutouts"], 1);
        assert!(c.vias.is_empty());
        for p in samples(&c, "Signal") {
            let r = ((p[0] - 7_000_000) as f64).hypot((p[1] - 4_000_000) as f64);
            assert!(r >= 1_500_000.0 + 500_000.0 + 125_000.0 - 1.0, "{p:?}");
        }
        assert!(
            run(&board.replace(
                "(gr_line (start 14 8) (end 0 8)",
                "(gr_line (start 14 8) (end 0 7.5)"
            ))
            .is_err()
        );
    }
    #[test]
    fn attaches_to_off_grid_and_arc_copper() {
        let b = format!(
            r#"{}(segment(start 2 4)(end 4.0123 5.1789)(width 0.25)(layer "F.Cu")(net 1))
            (arc(start 4.0123 5.1789)(mid 5 5.6)(end 5.9871 5.1789)(width 0.25)(layer "F.Cu")(net 1)))"#,
            &BOARD[..BOARD.len() - 1]
        );
        let (c, report) = run(&b).unwrap();
        assert_eq!(report["preserved"]["arcs"], 1);
        assert_eq!(report["preserved"]["off_grid"], 2);
        let ends: Vec<Pt> = c
            .routes
            .iter()
            .flat_map(|r| [r.points[0], *r.points.last().unwrap()])
            .collect();
        assert!(ends.contains(&[5_987_100, 5_178_900]), "{ends:?}");
        // The new branch never crosses back over the preserved arc.
        for p in samples(&c, "Signal") {
            assert!(p[0] >= 5_900_000, "{p:?}");
        }
        let foreign = format!(
            r#"{}(net 2 "Lone")(segment(start 7.0137 1)(end 7.0137 7)(width 0.3)(layer "F.Cu")(net 2)))"#,
            &BOARD[..BOARD.len() - 1]
        );
        let (c, _) = run(&foreign).unwrap();
        assert_eq!(c.vias.len(), 2, "single-pad net copper blocks F.Cu");
    }
    fn plane_board() -> String {
        let b = format!(
            r#"{}(net 2 "GND")(net 3 "+3V3")(net 4 "+5V")
            (footprint "G"(layer "F.Cu")(at 0 0)
            (pad "1" smd rect(at 4 1.5)(size 0.6 0.6)(layers "F.Cu")(net 2 "GND"))
            (pad "2" smd rect(at 10 1.5)(size 0.6 0.6)(layers "F.Cu")(net 2 "GND"))
            (pad "3" smd rect(at 7 6.5)(size 0.6 0.6)(layers "F.Cu")(net 2 "GND"))
            (pad "4" smd rect(at 3 6.5)(size 0.6 0.6)(layers "F.Cu")(net 3 "+3V3"))
            (pad "5" smd rect(at 5 6.5)(size 0.6 0.6)(layers "F.Cu")(net 3 "+3V3"))
            (pad "6" smd rect(at 9 6.5)(size 0.6 0.6)(layers "F.Cu")(net 4 "+5V"))
            (pad "7" smd rect(at 11 6.5)(size 0.6 0.6)(layers "F.Cu")(net 4 "+5V"))))"#,
            &BOARD[..BOARD.len() - 1]
        );
        expand_stack(&b, 4).unwrap()
    }
    #[test]
    fn plans_ground_plane_with_fanout() {
        let b = plane_board();
        let rules = json!({"planes":[{"net":"GND","layer":"In1.Cu"}]});
        let (c, report) = with_rules(&b, rules).unwrap();
        assert_eq!(c.zones.len(), 1);
        assert_eq!(
            (c.zones[0].net.as_str(), c.zones[0].layer.as_str()),
            ("GND", "In1.Cu")
        );
        assert_eq!(report["planes"]["planes"][0]["fanouts"], 3);
        assert_eq!(c.vias.iter().filter(|v| v.0 == "GND").count(), 3);
        assert!(
            c.routes
                .iter()
                .filter(|r| r.net == "GND")
                .all(|r| r.layer == "F.Cu")
        );
        assert!(c.routes.iter().all(|r| r.layer != "In1.Cu"));
        let text = edit_pcb(
            &c.with_vias(&b, || Ok("v".into())).unwrap(),
            &[],
            &c.routes,
            &c.zones,
            || Ok("u".into()),
        )
        .unwrap();
        assert!(text.contains(r#"(net_name "GND") (layer "In1.Cu")"#));
        // Automatic planning picks ground then the busiest supply.
        let (c, report) = with_rules(&b, json!({"auto_planes":true})).unwrap();
        let planes: Vec<_> = c
            .zones
            .iter()
            .map(|z| (z.net.as_str(), z.layer.as_str()))
            .collect();
        assert_eq!(planes, [("GND", "In1.Cu"), ("+3V3", "In2.Cu")]);
        assert_eq!(report["planes"]["auto"], true);
        assert!(with_rules(&b, json!({"planes":[{"net":"Nope","layer":"In1.Cu"}]})).is_err());
        assert!(with_rules(&b, json!({"planes":[{"net":"GND","layer":"In5.Cu"}]})).is_err());
    }
    #[test]
    fn split_plane_regions() {
        let b = plane_board();
        let left = json!([
            [0, 0],
            [7_000_000, 0],
            [7_000_000, 8_000_000],
            [0, 8_000_000]
        ]);
        let right = json!([
            [7_400_000, 0],
            [14_000_000, 0],
            [14_000_000, 8_000_000],
            [7_400_000, 8_000_000]
        ]);
        let rules = json!({"planes":[{"net":"+3V3","layer":"In2.Cu","region":left},{"net":"+5V","layer":"In2.Cu","region":right}]});
        let (c, _) = with_rules(&b, rules).unwrap();
        assert_eq!(c.zones.len(), 2);
        assert_ne!(c.zones[0].priority, c.zones[1].priority);
        for (net, p) in &c.vias {
            match net.as_str() {
                "+3V3" => assert!(p[0] <= 7_000_000),
                "+5V" => assert!(p[0] >= 7_400_000),
                _ => {}
            }
        }
        let missing = json!({"planes":[{"net":"+3V3","layer":"In2.Cu","region":left},{"net":"+5V","layer":"In2.Cu"}]});
        assert!(with_rules(&b, missing).is_err());
    }
    #[test]
    fn shove_reroutes_displaced_track() {
        let b = format!(
            r#"{}(net 2 "Cross")
            (footprint "X"(layer "F.Cu")(at 7 0)
            (pad "1" smd rect(at 0 1.2)(size 0.8 0.8)(layers "F.Cu")(net 2 "Cross"))
            (pad "2" smd rect(at 0 6.8)(size 0.8 0.8)(layers "F.Cu")(net 2 "Cross")))
            (segment(start 2 4)(end 12 4)(width 0.25)(layer "F.Cu")(net 1)(uuid "old")))"#,
            &BOARD[..BOARD.len() - 1]
        );
        let request = |pts: Value| -> Shove {
            serde_json::from_value(
                json!({"route":{"net":"Cross","layer":"F.Cu","width_nm":250000,"points":pts}}),
            )
            .unwrap()
        };
        let mut n = 0;
        let (text, c, report) = shove(
            &b,
            &Value::Null,
            &request(json!([[7000000, 1200000], [7000000, 6800000]])),
            3,
            Duration::from_secs(8),
            || {
                n += 1;
                Ok(format!("u{n}"))
            },
        )
        .unwrap();
        assert_eq!(report["ripped_segments"], 1);
        assert_eq!(report["shoved_nets"], json!(["Signal"]));
        assert!(!text.contains(r#"(uuid "old")"#) && text.contains("(start 7.000000 1.200000)"));
        assert_eq!(c.vias.len(), 2);
        assert!(c.routes.iter().all(|r| r.net == "Signal"));
        // Pads are never shoved.
        let err = shove(
            &b,
            &Value::Null,
            &request(json!([[7000000, 1200000], [2500000, 4000000]])),
            3,
            Duration::from_secs(8),
            || Ok("u".into()),
        );
        assert!(err.err().unwrap().to_string().contains("pad"));
    }
}
