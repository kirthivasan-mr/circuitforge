//! Constrained trees are routed and reserved before general maze search.
use super::*;
use serde::{Deserialize, Serialize};
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Constraints {
    pub pairs: Vec<Pair>,
    pub lengths: Vec<Length>,
    /// Dedicated plane layers. Plane nets are fanned out to vias, not routed.
    pub planes: Vec<super::Plane>,
    /// Assign ground and the busiest power nets to free inner layers.
    pub auto_planes: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub positive: [String; 2],
    pub negative: [String; 2],
    pub layer: String,
    pub gap_nm: i64,
    pub max_skew_nm: i64,
    pub target_nm: Option<i64>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Length {
    pub net: String,
    pub target_nm: i64,
    pub tolerance_nm: i64,
}
pub(super) struct Fixed {
    pub a: usize,
    pub b: usize,
    pub path: Vec<usize>,
}
fn length(g: &Grid, p: &[usize]) -> i64 {
    p.windows(2)
        .map(|w| {
            let a = g.xy(w[0]);
            let b = g.xy(w[1]);
            ((a[0] - b[0]) as f64).hypot((a[1] - b[1]) as f64)
        })
        .sum::<f64>()
        .round() as i64
}
fn clear(cells: &[Cell], g: &Grid, net: u16, p: &[usize]) -> bool {
    p.iter()
        .all(|&i| accepts(cells[i % g.n].track[i / g.n], net))
        && p.windows(2)
            .all(|w| w[0] / g.n == w[1] / g.n || accepts(cells[w[0] % g.n].via, net))
}
fn line(path: &mut Vec<usize>, start: usize, step: isize, count: usize) {
    path.extend((1..=count).map(|k| start.wrapping_add_signed(step * k as isize)));
}
// Insert a trapezoidal meander on a clear straight. Varying the 45-degree
// shoulders as well as amplitude gives sub-grid length increments.
fn tune(
    g: &Grid,
    cells: &[Cell],
    net: u16,
    p: &mut Vec<usize>,
    target: i64,
    tol: i64,
    deadline: Instant,
) -> Result<()> {
    let delta = target - length(g, p);
    if delta.abs() <= tol {
        return Ok(());
    }
    ensure!(delta > 0, "target shorter than routed length");
    let mut choices = vec![];
    for h in 1..=200_i64 {
        for k in 2..=h.min(20) {
            let extra =
                (2. * h as f64 - 2. * (2. - std::f64::consts::SQRT_2) * k as f64) * STEP as f64;
            let error = (extra.round() as i64 - delta).abs();
            if error <= tol {
                choices.push((error, h as usize, k as usize))
            }
        }
    }
    choices.sort();
    let mut runs = vec![];
    let mut i = 0;
    while i + 1 < p.len() {
        let step = p[i + 1] as isize - p[i] as isize;
        let mut j = i + 1;
        while j + 1 < p.len() && p[j + 1] as isize - p[j] as isize == step {
            j += 1
        }
        if step.unsigned_abs() == 1 || step.unsigned_abs() == g.w {
            runs.push((Reverse(j - i), i, step))
        }
        i = j;
    }
    runs.sort();
    for (_, h, k) in choices {
        for &(Reverse(n), start, step) in &runs {
            let span = 2 * k + 20;
            if n < span + 12 {
                continue;
            }
            for offset in (6..=n - span - 6).step_by(3) {
                ensure!(Instant::now() < deadline, "length tuning timeout");
                let a = start + offset;
                for side in [-1, 1] {
                    let perp = side * if step.abs() == 1 { g.w as isize } else { 1 };
                    let mut part = vec![p[a]];
                    let shoulder = k / 2;
                    for (dir, count) in [
                        (step + perp, shoulder),
                        (perp, h - k),
                        (step + perp, k - shoulder),
                        (step, 20),
                        (step - perp, k - shoulder),
                        (-perp, h - k),
                        (step - perp, shoulder),
                    ] {
                        let at = *part.last().unwrap();
                        line(&mut part, at, dir, count);
                    }
                    if part.iter().any(|&v| v / g.n != p[a] / g.n) || !clear(cells, g, net, &part) {
                        continue;
                    }
                    // Never fold back across another portion of the same path.
                    let other = p[..a.saturating_sub(12)]
                        .iter()
                        .chain(&p[(a + span + 13).min(p.len())..]);
                    if other
                        .filter(|&&v| v / g.n == p[a] / g.n)
                        .any(|&v| part.iter().any(|&u| g.metric(u, v) < 100))
                    {
                        continue;
                    }
                    let mut candidate = p.clone();
                    candidate.splice(a..=a + span, part);
                    if (target - length(g, &candidate)).abs() <= tol {
                        *p = candidate;
                        return Ok(());
                    }
                }
            }
        }
    }
    anyhow::bail!("no clear tuning window for {delta} nm additional length")
}

// Use a shared axis and a 45-degree middle section. Offset both bends by
// the normal distance between traces, rounded away from the clearance limit.
fn trunk(
    g: &Grid,
    ends: [Pt; 2],
    layer: usize,
    pitch: i64,
    spread: i64,
    side: i64,
    shift: i64,
) -> Option<Vec<usize>> {
    let [a, b] = ends;
    let axis = usize::from((b[1] - a[1]).abs() > (b[0] - a[0]).abs());
    let cross = 1 - axis;
    let dir = (b[axis] - a[axis]).signum();
    let run = (b[axis] - a[axis]).abs();
    let dy = b[cross] - a[cross];
    let base = |s: i64| if side < 0 { -(s / 2) } else { s - s / 2 };
    let off = base(pitch);
    let via = base(spread);
    let fan = (via - off).abs();
    let normal = (pitch as f64 * std::f64::consts::SQRT_2).ceil() as i64;
    let bend = (run - dy.abs()) / 2 + shift - (base(normal) - off) * dy.signum();
    let mut path = vec![];
    let mut last = None;
    for (x, y) in [
        (0, via),
        (8, via),
        (8 + fan, off),
        (bend, off),
        (bend + dy.abs(), dy + off),
        (run - 8 - fan, dy + off),
        (run - 8, dy + via),
        (run, dy + via),
    ] {
        let mut pt = a;
        pt[axis] += dir * x;
        pt[cross] += y;
        if pt[0] < 1 || pt[1] < 1 || pt[0] >= g.w as i64 - 1 || pt[1] >= (g.n / g.w) as i64 - 1 {
            return None;
        }
        let index = layer * g.n + pt[1] as usize * g.w + pt[0] as usize;
        if let Some((lx, ly)) = last {
            let dx: i64 = x - lx;
            if dx < 0 {
                return None;
            }
            if dx > 0 {
                let prior = *path.last()?;
                line(
                    &mut path,
                    prior,
                    (index as isize - prior as isize) / dx as isize,
                    dx as usize,
                );
            } else if y != ly {
                return None;
            }
        } else {
            path.push(index)
        }
        last = Some((x, y));
    }
    Some(path)
}

/// Stamp a path into every plane.
pub(super) type Stamp<'a> = dyn Fn(&mut [Vec<Cell>], u16, &[usize]) + 'a;
/// Stamp a path into one plane, given its index.
pub(super) type StampOne<'a> = dyn Fn(&mut [Cell], usize, u16, &[usize]) + 'a;
pub(super) struct Planner<'a> {
    pub g: &'a Grid,
    pub d: &'a Design,
    pub pins: &'a [Pin],
    pub names: &'a [String],
    pub cells: &'a mut Planes,
    /// Plane index of each net id.
    pub plane: &'a [usize],
    pub search: &'a mut Search,
    pub stamp: &'a Stamp<'a>,
    pub stamp_one: &'a StampOne<'a>,
}
impl Planner<'_> {
    fn pin(&self, id: &str) -> Result<usize> {
        ensure!(!id.is_empty(), "missing terminal");
        let mut it = self
            .pins
            .iter()
            .enumerate()
            .filter(|(_, v)| v.terminal == id);
        let (i, p) = it
            .next()
            .with_context(|| format!("unknown terminal {id}"))?;
        ensure!(
            it.next().is_none() && p.sites.contains(&p.center),
            "ambiguous or non-front terminal {id}"
        );
        Ok(i)
    }
    fn pair(&mut self, p: &Pair, ids: [[usize; 2]; 2]) -> Result<([Fixed; 2], Value)> {
        let g = self.g;
        let d = self.d;
        ensure!(
            (d.clearance..=3_000_000).contains(&p.gap_nm)
                && (0..=5_000_000).contains(&p.max_skew_nm),
            "invalid pair gap or skew"
        );
        let layer = LAYERS[1..g.layers]
            .iter()
            .position(|&l| l == p.layer)
            .context("pair trunk needs an enabled inner or back copper layer")?
            + 1;
        let nets = ids.map(|row| self.pins[row[0]].net);
        let cl = class(d, &self.names[nets[0] as usize - 1]);
        let k = self.plane[nets[0] as usize];
        ensure!(
            self.plane[nets[1] as usize] == k,
            "pair nets need the same net class dimensions"
        );
        let pitch = (p.gap_nm + cl.width + STEP - 1) / STEP;
        let spread = pitch.max((cl.via + cl.clearance + STEP - 1) / STEP + 3);
        let center = [0, 1].map(|k| {
            let [a, b] = ids.map(|row| self.pins[row[k]].center);
            [
                ((a % g.w + b % g.w) / 2) as i64,
                ((a / g.w + b / g.w) / 2) as i64,
            ]
        });
        let axis =
            usize::from((center[1][1] - center[0][1]).abs() > (center[1][0] - center[0][0]).abs());
        let dir = (center[1][axis] - center[0][axis]).signum();
        let separation = Brush::new(g, cl.width + p.gap_nm, 0);
        let mut last_reason = "no clear paired corridor".to_string();
        for advance in [45, 55, 35, 70, 90, 110, 135, 25] {
            let mut ends = center;
            ends[0][axis] += dir * advance;
            ends[1][axis] -= dir * advance;
            if (ends[1][axis] - ends[0][axis]) * dir < 30 {
                continue;
            }
            for shift in [0, 50, -50, 100, -100, 150, -150] {
                for side in [-1, 1] {
                    ensure!(
                        Instant::now() < self.search.deadline,
                        "pair routing timeout"
                    );
                    let Some(plus) = trunk(g, ends, layer, pitch, spread, side, shift) else {
                        continue;
                    };
                    let Some(minus) = trunk(g, ends, layer, pitch, spread, -side, shift) else {
                        continue;
                    };
                    let mut paths = [plus, minus];
                    if !(0..2).all(|i| {
                        clear(&self.cells[k], g, nets[i], &paths[i])
                            && [paths[i][0], *paths[i].last().unwrap()]
                                .iter()
                                .all(|&v| accepts(self.cells[k][v % g.n].via, nets[i]))
                    }) {
                        continue;
                    }
                    let mut tmp = self.cells[k].clone();
                    let mut ok = true;
                    for i in 0..2 {
                        let n = nets[i];
                        if !clear(&tmp, g, n, &paths[i]) {
                            ok = false;
                            break;
                        }
                        let mut escapes = vec![];
                        for k in 0..2 {
                            let via = paths[i][if k == 0 { 0 } else { paths[i].len() - 1 }] % g.n;
                            if !accepts(tmp[via].via, n) {
                                ok = false;
                                break;
                            }
                            let surface = Grid {
                                w: g.w,
                                n: g.n,
                                layers: 1,
                                origin: g.origin,
                            };
                            let Some(mut escape) = self.search.find(
                                &surface,
                                &tmp,
                                n,
                                &[self.pins[ids[i][k]].center],
                                &[via],
                                11,
                            )?
                            else {
                                ok = false;
                                break;
                            };
                            if k == 0 {
                                escape.reverse()
                            }
                            escapes.push(escape);
                        }
                        if !ok {
                            break;
                        }
                        let mut full = std::mem::take(&mut escapes[0]);
                        full.append(&mut paths[i]);
                        full.append(&mut escapes[1]);
                        (self.stamp_one)(&mut tmp, k, n, &full);
                        paths[i] = full;
                    }
                    if !ok {
                        continue;
                    }
                    // Keep tuning bumps outside the other leg's corridor, even
                    // when its specified gap exceeds the general net clearance.
                    let guard = |cells: &mut [Cell], i: usize, path: &[usize]| {
                        for &v in path.iter().filter(|&&v| v / g.n == layer) {
                            separation.stamp(cells, v % g.n, Some(layer), nets[i]);
                        }
                    };
                    for (i, path) in paths.iter().enumerate() {
                        guard(&mut tmp, i, path);
                    }
                    // Existing vias already reserve their own drill sites.
                    if !(0..2).all(|i| {
                        paths[i]
                            .iter()
                            .all(|&v| accepts(tmp[v % g.n].track[v / g.n], nets[i]))
                    }) {
                        continue;
                    }
                    let before = paths.each_ref().map(|v| length(g, v));
                    let target = p.target_nm.unwrap_or(before[0].max(before[1]));
                    ensure!((1..=2_000_000_000).contains(&target), "invalid pair target");
                    for i in 0..2 {
                        if let Err(e) = tune(
                            g,
                            &tmp,
                            nets[i],
                            &mut paths[i],
                            target,
                            p.max_skew_nm / 2,
                            self.search.deadline,
                        ) {
                            last_reason = e.to_string();
                            ok = false;
                            break;
                        }
                        (self.stamp_one)(&mut tmp, k, nets[i], &paths[i]);
                        guard(&mut tmp, i, &paths[i]);
                    }
                    if !ok {
                        continue;
                    }
                    let lengths = paths.each_ref().map(|v| length(g, v));
                    let skew = (lengths[0] - lengths[1]).abs();
                    if skew > p.max_skew_nm {
                        continue;
                    }
                    let report = json!({"positive":p.positive,"negative":p.negative,"layer":p.layer,"before_nm":before,"lengths_nm":lengths,"skew_nm":skew,"max_skew_nm":p.max_skew_nm,"straight_gap_nm":pitch*STEP-cl.width,"requested_gap_nm":p.gap_nm,"vias_per_leg":2});
                    return Ok((
                        [0, 1].map(|i| Fixed {
                            a: ids[i][0],
                            b: ids[i][1],
                            path: std::mem::take(&mut paths[i]),
                        }),
                        report,
                    ));
                }
            }
        }
        anyhow::bail!("pair constraints unsatisfied: {last_reason}")
    }
    pub fn prepare(&mut self, rules: &Constraints) -> Result<(Vec<Fixed>, Value)> {
        let mut fixed = vec![];
        let mut pairs = vec![];
        let mut lengths = vec![];
        let mut used = std::collections::BTreeSet::new();
        for p in &rules.pairs {
            let ids = [
                [self.pin(&p.positive[0])?, self.pin(&p.positive[1])?],
                [self.pin(&p.negative[0])?, self.pin(&p.negative[1])?],
            ];
            for [a, b] in ids {
                ensure!(
                    a != b && self.pins[a].net == self.pins[b].net && used.insert(self.pins[a].net),
                    "pair requires two distinct nets and unique endpoints"
                );
            }
            let (legs, report) = self.pair(p, ids)?;
            for leg in legs {
                (self.stamp)(self.cells, self.pins[leg.a].net, &leg.path);
                fixed.push(leg)
            }
            pairs.push(report);
        }
        for rule in &rules.lengths {
            ensure!(
                (1..=2_000_000_000).contains(&rule.target_nm)
                    && (0..=10_000_000).contains(&rule.tolerance_nm),
                "invalid length request"
            );
            let net = self
                .names
                .iter()
                .position(|n| *n == rule.net)
                .context("unknown length net")? as u16
                + 1;
            let sites: Vec<_> = self
                .pins
                .iter()
                .enumerate()
                .filter(|(_, p)| p.net == net)
                .collect();
            ensure!(
                sites.len() == 2
                    && sites.iter().all(|(_, p)| !p.terminal.is_empty())
                    && used.insert(net),
                "length target needs a unique two-terminal net"
            );
            let k = self.plane[net as usize];
            let mut path = self
                .search
                .find(
                    self.g,
                    &self.cells[k],
                    net,
                    &sites[0].1.sites,
                    &sites[1].1.sites,
                    11,
                )?
                .context("no path for length target")?;
            let before = length(self.g, &path);
            tune(
                self.g,
                &self.cells[k],
                net,
                &mut path,
                rule.target_nm,
                rule.tolerance_nm,
                self.search.deadline,
            )?;
            let after = length(self.g, &path);
            (self.stamp)(self.cells, net, &path);
            lengths.push(json!({"net":rule.net,"before_nm":before,"length_nm":after,"target_nm":rule.target_nm,"tolerance_nm":rule.tolerance_nm}));
            fixed.push(Fixed {
                a: sites[0].0,
                b: sites[1].0,
                path,
            });
        }
        Ok((fixed, json!({"pairs":pairs,"lengths":lengths})))
    }
}
