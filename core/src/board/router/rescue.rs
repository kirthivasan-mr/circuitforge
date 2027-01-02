//! Close the connections that whole passes leave open. A blocked link may run
//! through the tracks of other nets at a price. The tracks it crosses are
//! taken up and routed again around it. Places where that happened become
//! dearer, so two nets do not push each other out for ever (negotiated
//! congestion, as in PathFinder). Pads, edges, saved copper, plane fanouts and
//! constrained nets are never crossed. The best state is kept, so the result
//! never has more open connections than the passes reached.
use super::*;
use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Side of the square areas that are restored together, in grid steps.
pub(super) const TILE: usize = 16;

/// Grid steps that share one record of how often tracks gave way there.
const SPOT: usize = 4;
pub(super) fn spot(g: &Grid, site: usize) -> usize {
    let at = site % g.n;
    let wide = g.w.div_ceil(SPOT);
    let all = wide * (g.n / g.w).div_ceil(SPOT);
    site / g.n * all + at / g.w / SPOT * wide + at % g.w / SPOT
}

/// What a search pays, in tenths of a grid step.
#[derive(Clone, Copy)]
pub(super) struct Prices {
    /// One layer change. Cheap, because a blocked link mostly needs one.
    pub via: u32,
    /// A step through the clearance area of another net's track.
    pub toll: u32,
    /// The same for each time that tracks gave way at that spot before.
    pub past: u32,
    /// Pull towards the target.
    pub bias: u32,
}
/// No set of prices is best on every board, so these run side by side.
const PRICES: [Prices; 6] = [
    Prices {
        via: 60,
        toll: 40,
        past: 10,
        bias: 18,
    },
    Prices {
        via: 60,
        toll: 60,
        past: 20,
        bias: 18,
    },
    Prices {
        via: 40,
        toll: 50,
        past: 10,
        bias: 18,
    },
    Prices {
        via: 100,
        toll: 40,
        past: 10,
        bias: 18,
    },
    Prices {
        via: 60,
        toll: 40,
        past: 5,
        bias: 22,
    },
    Prices {
        via: 60,
        toll: 80,
        past: 10,
        bias: 18,
    },
];
/// Searches without fewer open connections before a run gives up.
const STALL: usize = 3000;
/// Searches without progress before a run goes on from the best state of all.
const LOST: usize = 300;

/// Open connections, links and their paths.
struct State(usize, Vec<Link>, Vec<Vec<usize>>);

/// Marks a path of a net on the occupancy plane with this number.
type Stamp<'a> = dyn Fn(&mut [Cell], usize, u16, &[usize]) + Sync + 'a;

pub(super) struct Rescue<'a> {
    pub g: &'a Grid,
    pub pins: &'a [Pin],
    pub fixed: &'a [Fixed],
    pub plane: &'a [usize],
    /// Occupancy without any of the tracks that may move.
    pub hard: &'a [Vec<Cell>],
    pub stamp_one: &'a Stamp<'a>,
    /// The widest reach of any stamp, in tiles.
    pub reach: usize,
    /// For the progress: all connections of the run, and open ones that are not links.
    pub total: usize,
    pub planes_open: usize,
    /// Cells of the narrow pieces that belong to a path.
    pub necks: &'a (dyn Fn(&[usize]) -> Vec<usize> + Sync),
}
#[derive(Default)]
pub(super) struct Outcome {
    pub before: usize,
    pub after: usize,
    pub searches: usize,
    pub taken_up: usize,
    pub elapsed_ms: u128,
}

impl Rescue<'_> {
    fn forest(&self) -> Forest {
        let mut forest = Forest::new(self.pins);
        for leg in self.fixed {
            forest.join(leg.a, leg.b, &[])
        }
        forest
    }
    /// Work out what the remaining paths of a net really join, and give its
    /// links without a path the connections that are missing. A path that
    /// hung on a removed one is removed as well.
    fn relink(&self, net: u16, edges: &mut [Link], paths: &mut [Vec<usize>]) {
        let mine: Vec<usize> = (0..edges.len()).filter(|&i| edges[i].net == net).collect();
        let mut forest = self.forest();
        let mut at = BTreeMap::<usize, usize>::new();
        for (p, pin) in self.pins.iter().enumerate().filter(|(_, p)| p.net == net) {
            for &s in &pin.sites {
                at.entry(s).or_insert(p);
            }
        }
        let mut open: Vec<usize> = mine
            .iter()
            .copied()
            .filter(|&i| !paths[i].is_empty())
            .collect();
        loop {
            let before = open.len();
            open.retain(|&i| {
                let path = &paths[i];
                let (Some(&a), Some(&b)) = (at.get(&path[0]), at.get(path.last().unwrap())) else {
                    return true;
                };
                if forest.root[a] == forest.root[b] {
                    return true;
                }
                forest.join(a, b, &[]);
                (edges[i].a, edges[i].b) = (a, b);
                for &s in path {
                    at.entry(s).or_insert(a);
                }
                false
            });
            if open.len() == before {
                break;
            }
        }
        for i in open {
            paths[i].clear()
        }
        let members: Vec<usize> = (0..self.pins.len())
            .filter(|&p| self.pins[p].net == net)
            .collect();
        for &i in mine.iter().filter(|&&i| paths[i].is_empty()) {
            let near = members
                .iter()
                .flat_map(|&a| members.iter().map(move |&b| (a, b)))
                .filter(|&(a, b)| a < b && forest.root[a] != forest.root[b])
                .min_by_key(|&(a, b)| self.g.metric(self.pins[a].center, self.pins[b].center));
            if let Some((a, b)) = near {
                forest.join(a, b, &[]);
                edges[i].length = self.g.metric(self.pins[a].center, self.pins[b].center);
                (edges[i].a, edges[i].b) = (a, b);
            }
        }
    }
    /// Copper of the two groups that a link has to join.
    fn ends(&self, link: usize, edges: &[Link], paths: &[Vec<usize>]) -> [Vec<usize>; 2] {
        let mut forest = self.forest();
        for (e, path) in edges.iter().zip(paths) {
            if e.net == edges[link].net && !path.is_empty() {
                forest.join(e.a, e.b, path)
            }
        }
        [edges[link].a, edges[link].b].map(|p| forest.sites[forest.root[p]].clone())
    }
    /// Tiles of the board within `more` tiles of some cells.
    fn tiles(&self, sites: impl Iterator<Item = usize>, more: usize) -> Vec<bool> {
        let (w, h) = (
            self.g.w.div_ceil(TILE),
            (self.g.n / self.g.w).div_ceil(TILE),
        );
        let mut out = vec![false; w * h];
        for i in sites {
            let at = i % self.g.n;
            out[at / self.g.w / TILE * w + at % self.g.w / TILE] = true
        }
        for _ in 0..more {
            let old = out.clone();
            for (t, _) in old.iter().enumerate().filter(|(_, v)| **v) {
                for y in (t / w).saturating_sub(1)..=(t / w + 1).min(h - 1) {
                    for x in (t % w).saturating_sub(1)..=(t % w + 1).min(w - 1) {
                        out[y * w + x] = true
                    }
                }
            }
        }
        out
    }
    fn within(&self, tiles: &[bool], i: usize) -> bool {
        let at = i % self.g.n;
        tiles[at / self.g.w / TILE * self.g.w.div_ceil(TILE) + at % self.g.w / TILE]
    }
    /// Set the cells of some tiles back to `from`, or to nothing.
    fn restore(&self, cells: &mut [Cell], from: Option<&[Cell]>, tiles: &[bool]) {
        let g = self.g;
        for (t, _) in tiles.iter().enumerate().filter(|(_, v)| **v) {
            let w = g.w.div_ceil(TILE);
            let x = t % w * TILE;
            for y in (t / w * TILE..(t / w + 1) * TILE).take_while(|y| y * g.w < g.n) {
                let run = y * g.w + x..y * g.w + (x + TILE).min(g.w);
                match from {
                    Some(f) => cells[run.clone()].copy_from_slice(&f[run]),
                    None => cells[run].fill(Cell::default()),
                }
            }
        }
    }
    /// Cells of a path and of the narrow pieces at its ends.
    fn trail(&self, path: &[usize]) -> Vec<usize> {
        path.iter().copied().chain((self.necks)(path)).collect()
    }
    /// Stamps cannot be taken back. Restore the area of tracks that are gone
    /// and stamp the parts of the others again that reach into it.
    fn lift(&self, cells: &mut Planes, gone: &[&Vec<usize>], edges: &[Link], paths: &[Vec<usize>]) {
        let sites = || gone.iter().flat_map(|p| self.trail(p));
        let (area, near) = (
            self.tiles(sites(), self.reach),
            self.tiles(sites(), 2 * self.reach),
        );
        for (c, h) in cells.iter_mut().zip(self.hard) {
            self.restore(c, Some(h), &area)
        }
        for (e, p) in edges.iter().zip(paths).filter(|(_, p)| !p.is_empty()) {
            let mut put = |part: &[usize]| {
                for (k, c) in cells.iter_mut().enumerate() {
                    (self.stamp_one)(c, k, e.net, part)
                }
            };
            if (self.necks)(p).iter().any(|&i| self.within(&near, i)) {
                put(&p[..1]);
                put(&p[p.len() - 1..]);
            }
            let mut start = None;
            for (j, &i) in p.iter().enumerate() {
                match (self.within(&near, i), start) {
                    (true, None) => start = Some(j),
                    (false, Some(s)) => {
                        put(&p[s..j]);
                        start = None
                    }
                    _ => {}
                }
            }
            if let Some(s) = start {
                put(&p[s..])
            }
        }
    }
    fn legal(&self, cells: &[Cell], net: u16, path: &[usize]) -> bool {
        path.iter()
            .all(|&i| accepts(cells[i % self.g.n].track[i / self.g.n], net))
            && path
                .windows(2)
                .filter(|w| w[0] / self.g.n != w[1] / self.g.n)
                .all(|w| accepts(cells[w[1] % self.g.n].via, net))
    }
    /// Runs the price sets side by side and keeps the state with the fewest
    /// open connections, then the shortest one.
    pub fn best(
        &self,
        threads: usize,
        edges: &mut Vec<Link>,
        paths: &mut Vec<Vec<usize>>,
        until: Instant,
    ) -> Outcome {
        let begin = Instant::now();
        let finished = AtomicBool::new(false);
        let open = paths.iter().filter(|p| p.is_empty()).count();
        let shared = &Mutex::new(State(open, edges.clone(), paths.clone()));
        let (start, finished) = ((edges.clone(), paths.clone()), &finished);
        let runs: Vec<_> = std::thread::scope(|scope| {
            let handles: Vec<_> = PRICES[..threads.clamp(1, PRICES.len())]
                .iter()
                .map(|&prices| {
                    let (mut edges, mut paths) = start.clone();
                    scope.spawn(move || {
                        let out = self.run(prices, &mut edges, &mut paths, until, finished, shared);
                        (out, edges, paths)
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        let searches = runs.iter().map(|r| r.0.searches).sum();
        let steps = |p: &[Vec<usize>]| p.iter().map(Vec::len).sum::<usize>();
        let first = runs.into_iter().min_by_key(|r| (r.0.after, steps(&r.2)));
        let mut out = Outcome::default();
        if let Some(best) = first {
            (out, *edges, *paths) = best
        }
        out.searches = searches;
        out.elapsed_ms = begin.elapsed().as_millis();
        out
    }
    /// Runs until everything is connected, the time is up, or no link gets
    /// further.
    fn run(
        &self,
        prices: Prices,
        edges: &mut Vec<Link>,
        paths: &mut Vec<Vec<usize>>,
        until: Instant,
        finished: &AtomicBool,
        shared: &Mutex<State>,
    ) -> Outcome {
        let mut search = Search::new(self.g.n * self.g.layers, until);
        search.via_cost = prices.via;
        let g = self.g;
        let mut out = Outcome {
            before: paths.iter().filter(|p| p.is_empty()).count(),
            ..Default::default()
        };
        out.after = out.before;
        let mut best = (edges.clone(), paths.clone());
        let filled = |edges: &[Link], paths: &[Vec<usize>]| {
            let mut cells = self.hard.to_vec();
            for (e, p) in edges.iter().zip(paths) {
                for (k, c) in cells.iter_mut().enumerate() {
                    (self.stamp_one)(c, k, e.net, p)
                }
            }
            cells
        };
        let mut cells = filled(edges, paths);
        let mut marks = vec![vec![Cell::default(); g.n]; cells.len()];
        // How often tracks had to give way at a spot.
        let mut worn = vec![0_u16; spot(g, g.n * g.layers - 1) + 1];
        let open =
            |paths: &[Vec<usize>]| (0..paths.len()).filter(|&i| paths[i].is_empty()).collect();
        let mut queue: VecDeque<usize> = open(paths);
        // Links that only pads, edges or saved copper stop.
        let mut walled = BTreeSet::new();
        let (mut progress, mut turn) = (0, 0);
        while !finished.load(Ordering::Relaxed) && out.searches < progress + STALL {
            if out.searches >= turn + LOST {
                // Lost: go on from the best state that any run found. The spots that were
                // crowded stay dearer, so it takes another way.
                turn = out.searches;
                let State(fewest, e, p) = &*shared.lock().unwrap();
                (*edges, *paths) = (e.clone(), p.clone());
                if *fewest < out.after {
                    (out.after, best) = (*fewest, (e.clone(), p.clone()));
                }
                cells = filled(edges, paths);
                queue = open(paths);
                let first = out.searches / LOST % queue.len().max(1);
                queue.rotate_left(first);
                for w in &mut worn {
                    *w /= 2
                }
            }
            let Some(link) = queue.pop_front() else {
                queue = open(paths);
                queue.retain(|&i| !walled.contains(&[edges[i].a, edges[i].b]));
                if queue.is_empty() {
                    break;
                }
                continue;
            };
            if !paths[link].is_empty() {
                continue;
            }
            out.searches += 1;
            let net = edges[link].net;
            let k = self.plane[net as usize];
            let [a, b] = self.ends(link, edges, paths);
            // Vias of this net, for the distance between their holes.
            let holes: Vec<[usize; 2]> = edges
                .iter()
                .zip(&*paths)
                .filter(|(e, _)| e.net == net)
                .flat_map(|(_, p)| p.windows(2))
                .filter(|w| w[0] / g.n != w[1] / g.n)
                .map(|w| [w[0], w[1]])
                .collect();
            for hole in &holes {
                (self.stamp_one)(&mut marks[k], k, net, hole)
            }
            let planes = [&cells[k][..], &self.hard[k], &marks[k]];
            let mut found = search.through(g, planes, prices, &worn, net, &a, &b);
            if matches!(found, Ok(None)) && search.capped {
                let hurry = Prices { bias: 40, ..prices };
                found = search.through(g, planes, hurry, &worn, net, &a, &b);
            }
            let area = self.tiles(holes.iter().map(|w| w[0]), self.reach);
            self.restore(&mut marks[k], None, &area);
            let Ok(found) = found else {
                break;
            };
            let Some(path) = found else {
                if !search.capped {
                    walled.insert([edges[link].a, edges[link].b]);
                }
                continue;
            };
            // Which tracks lie in the clearance area of the new one?
            for (k, m) in marks.iter_mut().enumerate() {
                (self.stamp_one)(m, k, net, &path)
            }
            let mut hit = vec![];
            let mut spots = BTreeSet::new();
            for (i, p) in paths.iter().enumerate() {
                let other = edges[i].net;
                if other == net || p.is_empty() {
                    continue;
                }
                let m = &marks[self.plane[other as usize]];
                let track = |&i: &usize| accepts(m[i % g.n].track[i / g.n], other);
                if !self.legal(m, other, p) || !(self.necks)(p).iter().all(track) {
                    spots.extend(p.iter().filter(|i| !track(i)).map(|&i| spot(g, i)));
                    hit.push(i)
                }
            }
            let area = self.tiles(self.trail(&path).into_iter(), self.reach);
            for m in &mut marks {
                self.restore(m, None, &area)
            }
            if !hit.is_empty() {
                let given = |i: &&usize| !accepts(cells[k][**i % g.n].track[**i / g.n], net);
                spots.extend(path.iter().filter(given).map(|&i| spot(g, i)));
            }
            for s in spots {
                worn[s] = worn[s].saturating_add(1)
            }
            let saved = (edges.clone(), paths.clone());
            for &i in &hit {
                paths[i].clear()
            }
            for net in hit.iter().map(|&i| edges[i].net).collect::<BTreeSet<_>>() {
                self.relink(net, edges, paths)
            }
            let gone: Vec<usize> = (0..paths.len())
                .filter(|&i| paths[i].is_empty() && !saved.1[i].is_empty())
                .collect();
            let old: Vec<&Vec<usize>> = gone.iter().map(|&i| &saved.1[i]).collect();
            if !gone.is_empty() {
                self.lift(&mut cells, &old, edges, paths)
            }
            if !self.legal(&cells[k], net, &path) {
                // Not explained by the tracks that were taken up: undo.
                for &i in &gone {
                    for (k, c) in cells.iter_mut().enumerate() {
                        (self.stamp_one)(c, k, saved.0[i].net, &saved.1[i])
                    }
                }
                (*edges, *paths) = saved;
                continue;
            }
            for (k, c) in cells.iter_mut().enumerate() {
                (self.stamp_one)(c, k, net, &path)
            }
            paths[link] = path;
            out.taken_up += gone.len();
            // Short links first: they have the least room to go elsewhere.
            let mut gone = gone;
            gone.sort_by_key(|&i| Reverse(edges[i].length));
            for i in gone {
                queue.push_front(i)
            }
            let missing = paths.iter().filter(|p| p.is_empty()).count();
            if missing == 0 {
                finished.store(true, Ordering::Relaxed)
            }
            if missing < out.after {
                out.after = missing;
                best = (edges.clone(), paths.clone());
                let mut all = shared.lock().unwrap();
                if missing < all.0 {
                    watch::show("Making room", missing + self.planes_open, self.total);
                    *all = State(missing, edges.clone(), paths.clone())
                }
                (progress, turn) = (out.searches, out.searches);
            }
        }
        (*edges, *paths) = best;
        out
    }
}
