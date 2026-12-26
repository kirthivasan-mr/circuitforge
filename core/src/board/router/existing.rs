//! Preserve the source copper verbatim, on or off the routing grid. Tracks
//! at any angle, arcs, vias at any position and size and unconnected copper
//! graphics are stamped as exact clearance shapes. Connectivity is
//! geometric: an anchor (track end or via centre) joins any same-net copper
//! it lies inside on a shared layer, as KiCad's connectivity does. Each
//! connected group becomes one terminal, attached at its dangling ends where
//! it has any; an off-grid end is reached by a short final segment.
use super::*;
use crate::board::outline;

struct Item {
    net: u16,
    /// Layer bit mask. A via covers every layer it spans.
    mask: u8,
    /// Track centreline; a single point for a via.
    pts: Vec<Pt>,
    /// Half copper width, or via radius.
    half: i64,
    via: bool,
    /// Tessellated from a curve: allow the chord deviation as extra clearance.
    curved: bool,
}

fn polyline_gap(p: Pt, pts: &[Pt]) -> f64 {
    if pts.len() == 1 {
        return ((p[0] - pts[0][0]) as f64).hypot((p[1] - pts[0][1]) as f64);
    }
    pts.windows(2)
        .map(|w| seg(p, w[0], w[1]))
        .fold(f64::INFINITY, f64::min)
}

fn find(root: &mut [usize], i: usize) -> usize {
    let mut r = i;
    while root[r] != r {
        r = root[r]
    }
    let mut j = i;
    while root[j] != r {
        let next = root[j];
        root[j] = r;
        j = next;
    }
    r
}

pub(super) struct Kept {
    pub report: Value,
    pub snaps: Snaps,
    /// Pads (`Design::pads` indices) already joined to a through via of their net.
    pub reached: BTreeSet<usize>,
}

fn layer_mask(d: &Design, names: &[&str]) -> Result<u8> {
    let mut m = 0;
    for n in names {
        let l = LAYERS[..d.layer_count]
            .iter()
            .position(|v| v == n)
            .with_context(|| format!("unknown copper layer {n}"))?;
        m |= 1 << l;
    }
    Ok(m)
}

/// Physical stack order: F.Cu, In1..In(n-2), B.Cu, as LAYERS indices.
fn physical(count: usize) -> Vec<usize> {
    let mut v = vec![0];
    v.extend(2..count);
    v.push(1);
    v
}

#[allow(clippy::too_many_arguments)]
pub(super) fn reserve(
    src: &str,
    d: &Design,
    g: &Grid,
    planes: &mut Planes,
    profiles: &[Prof],
    plane: &[usize],
    pins: &mut Vec<Pin>,
    ids: &BTreeMap<String, u16>,
    deadline: Instant,
) -> Result<Kept> {
    let b = root(src)?;
    let mut items = vec![];
    let (mut segments, mut vias, mut arcs, mut off_grid, mut graphics) = (0, 0, 0, 0, 0);
    let on_grid = |p: Pt| (0..2).all(|k| (p[k] - g.origin[k]) % STEP == 0);
    let net_of = |item: &Node| -> Result<u16> {
        let code = item.field("net");
        if b.named_nets() {
            return Ok(ids.get(code).copied().unwrap_or(WALL));
        }
        if code.is_empty() || code == "0" {
            return Ok(WALL);
        }
        let name = b
            .all("net")
            .find(|n| n.arg(1) == code)
            .context("undefined fixed net")?
            .arg(2);
        // Copper on a net with fewer than two pads is an obstacle for every net.
        Ok(ids.get(name).copied().unwrap_or(WALL))
    };
    for item in b.kids.iter() {
        let tag = item.tag();
        let copper_graphic = tag.starts_with("gr_") && item.field("layer").ends_with(".Cu");
        if !matches!(tag, "segment" | "arc" | "via") && !copper_graphic {
            continue;
        }
        ensure!(items.len() < 20_000, "too much existing copper");
        let net = if copper_graphic { WALL } else { net_of(item)? };
        let at = |key: &str| -> Result<Pt> {
            pos(item.all(key).next().context("missing copper coordinate")?)
        };
        match tag {
            "via" => {
                let size = nm(item.field("size"))?;
                ensure!(
                    (10_000..=10_000_000).contains(&size) && item.all("padstack").next().is_none(),
                    "unsupported fixed via"
                );
                let layers = item.all("layers").next().context("missing via layers")?;
                let ends = [layers.arg(1), layers.arg(2)];
                let order = physical(d.layer_count);
                let span = ends.map(|n| {
                    LAYERS
                        .iter()
                        .position(|v| *v == n)
                        .and_then(|l| order.iter().position(|&o| o == l))
                });
                let [Some(x), Some(y)] = span else {
                    anyhow::bail!("unknown via layers")
                };
                let mask = order[x.min(y)..=x.max(y)]
                    .iter()
                    .fold(0u8, |m, &l| m | 1 << l);
                let p = at("at")?;
                off_grid += usize::from(!on_grid(p));
                vias += 1;
                items.push(Item {
                    net,
                    mask,
                    pts: vec![p],
                    half: size / 2,
                    via: true,
                    curved: false,
                });
            }
            _ => {
                let mask = layer_mask(d, &[item.field("layer")])?;
                let width = if copper_graphic {
                    item.all("stroke")
                        .next()
                        .map_or(Ok(0), |s| nm(s.field("width")))?
                } else {
                    nm(item.field("width"))?
                };
                let mut pts = vec![];
                match tag {
                    "segment" | "gr_line" => pts.extend([at("start")?, at("end")?]),
                    "arc" | "gr_arc" => {
                        let a = at("start")?;
                        pts.push(a);
                        pts.extend(outline::arc(a, at("mid")?, at("end")?)?);
                        arcs += usize::from(tag == "arc");
                    }
                    "gr_rect" => {
                        let [a, c] = [at("start")?, at("end")?];
                        pts.extend([a, [c[0], a[1]], c, [a[0], c[1]], a]);
                    }
                    "gr_circle" => {
                        let [c, e] = [at("center")?, at("end")?];
                        let r = ((e[0] - c[0]) as f64).hypot((e[1] - c[1]) as f64) as i64;
                        // Conservatively block the whole disc, filled or not.
                        items.push(Item {
                            net,
                            mask,
                            pts: vec![c],
                            half: r + width / 2 + 1,
                            via: false,
                            curved: false,
                        });
                        graphics += 1;
                        continue;
                    }
                    "gr_poly" => {
                        let list = item.all("pts").next().context("copper polygon")?;
                        pts.extend(list.all("xy").map(pos).collect::<Result<Vec<_>>>()?);
                        ensure!(pts.len() >= 2, "invalid copper polygon");
                        pts.push(pts[0]);
                    }
                    other => anyhow::bail!("unsupported copper graphic {other}"),
                }
                ensure!(
                    (copper_graphic || (10_000..=10_000_000).contains(&width)) && pts.len() >= 2,
                    "unsupported fixed copper dimensions"
                );
                if copper_graphic {
                    graphics += 1;
                    // Filled shapes block their interior as well.
                    if matches!(tag, "gr_poly" | "gr_rect")
                        && matches!(item.field("fill"), "yes" | "solid")
                    {
                        let lo = [0, 1].map(|k| pts.iter().map(|p| p[k]).min().unwrap());
                        let hi = [0, 1].map(|k| pts.iter().map(|p| p[k]).max().unwrap());
                        let l = mask.trailing_zeros() as usize;
                        for i in g.rect(lo, hi, 0) {
                            if outline::inside(g.xy(i), &pts) {
                                for cells in planes.iter_mut() {
                                    cells[i].track[l] = WALL
                                }
                            }
                        }
                    }
                } else {
                    segments += usize::from(tag == "segment");
                    off_grid += usize::from(
                        !pts.iter().all(|&p| on_grid(p))
                            || pts.windows(2).any(|w| {
                                let [dx, dy] = [0, 1].map(|k| (w[1][k] - w[0][k]).abs());
                                dx != 0 && dy != 0 && dx != dy
                            }),
                    );
                }
                items.push(Item {
                    net,
                    mask,
                    half: width / 2,
                    via: false,
                    curved: pts.len() > 2 && matches!(tag, "arc" | "gr_arc"),
                    pts,
                });
            }
        }
    }
    // Stamp exact clearance shapes into every plane for its searcher profile.
    for (k, it) in items.iter().enumerate() {
        if k % 256 == 0 {
            ensure!(Instant::now() < deadline, "fixed copper timeout");
        }
        let own = if it.net == WALL {
            d.classes.iter().map(|c| c.clearance).max().unwrap()
        } else {
            class(
                d,
                &d.pads
                    .iter()
                    .find(|p| ids.get(&p.net) == Some(&it.net))
                    .unwrap()
                    .net,
            )
            .clearance
        };
        let chord = if it.curved { outline::CHORD } else { 0 };
        let cross = if it.via { 1500 } else { 0 };
        let lo = [0, 1].map(|k| it.pts.iter().map(|p| p[k]).min().unwrap());
        let hi = [0, 1].map(|k| it.pts.iter().map(|p| p[k]).max().unwrap());
        for (cells, s) in planes.iter_mut().zip(profiles) {
            let c = own.max(s.clearance);
            let track_r = it.half + c + s.width / 2 + chord + cross;
            let via_r = it.half + c + s.via / 2 + chord + 1500 - cross;
            for i in g.rect(lo, hi, track_r.max(via_r)) {
                let gap = polyline_gap(g.xy(i), &it.pts);
                let cell = &mut cells[i];
                if gap < track_r as f64 {
                    for (l, t) in cell.track.iter_mut().enumerate().take(g.layers) {
                        if it.mask & (1 << l) != 0 {
                            merge(t, it.net)
                        }
                    }
                }
                if it.via && gap < (it.half + s.via / 2 + 2000) as f64 {
                    // Holes of one net need their distance as well.
                    cell.via = WALL
                } else if gap < via_r as f64 {
                    merge(&mut cell.via, it.net)
                }
            }
        }
    }
    // Connectivity over items and pads of each net.
    let nodes = items.len();
    let pad_ids: Vec<usize> = (0..d.pads.len())
        .filter(|&i| ids.contains_key(&d.pads[i].net))
        .collect();
    let mut root_of: Vec<usize> = (0..nodes + pad_ids.len()).collect();
    let mut degree = vec![[0usize; 2]; nodes];
    let pad_net = |j: usize| ids[&d.pads[pad_ids[j]].net];
    for (x, it) in items.iter().enumerate() {
        if it.net == WALL {
            continue;
        }
        let anchors: Vec<(usize, Pt)> = if it.via {
            vec![(0, it.pts[0])]
        } else {
            vec![(0, it.pts[0]), (1, *it.pts.last().unwrap())]
        };
        for (end, p) in anchors {
            for (y, other) in items.iter().enumerate() {
                if y == x || other.net != it.net || other.mask & it.mask == 0 {
                    continue;
                }
                if polyline_gap(p, &other.pts) <= other.half as f64 + 1.0 {
                    degree[x][end] += 1;
                    let (a, b) = (find(&mut root_of, x), find(&mut root_of, y));
                    root_of[a] = b;
                }
            }
            for (j, &pi) in pad_ids.iter().enumerate() {
                let pad = &d.pads[pi];
                if pad_net(j) == it.net && pad.mask & it.mask != 0 && distance(p, pad) <= 0 {
                    degree[x][end] += 1;
                    let (a, b) = (find(&mut root_of, x), find(&mut root_of, nodes + j));
                    root_of[a] = b;
                }
            }
        }
    }
    let mut snaps = Snaps::new();
    let mut reached = BTreeSet::new();
    let mut groups = BTreeMap::<usize, (u16, Vec<usize>, Vec<usize>)>::new();
    for (x, it) in items.iter().enumerate() {
        if it.net != WALL {
            let r = find(&mut root_of, x);
            let e = groups.entry(r).or_insert((it.net, vec![], vec![]));
            e.1.push(x);
        }
    }
    let nets: BTreeSet<u16> = groups.values().map(|v| v.0).collect();
    for (j, &pi) in pad_ids.iter().enumerate() {
        let r = find(&mut root_of, nodes + j);
        if let Some(e) = groups.get_mut(&r) {
            e.2.push(pi);
        }
    }
    // Grid sites on a layer within `radius` of p that the net may occupy.
    let access = |cells: &[Cell], net: u16, p: Pt, mask: u8, radius: i64| -> Vec<usize> {
        let mut v = vec![];
        for i in g.rect(p, p, radius) {
            let q = g.xy(i);
            if sq(q[0] - p[0]) + sq(q[1] - p[1]) > sq(radius) {
                continue;
            }
            for (l, &t) in cells[i].track.iter().enumerate().take(g.layers) {
                if mask & (1 << l) != 0 && accepts(t, net) {
                    v.push(l * g.n + i)
                }
            }
        }
        v.sort_by_key(|&s| {
            let q = g.xy(s % g.n);
            sq(q[0] - p[0]) + sq(q[1] - p[1])
        });
        v
    };
    let old: Vec<Pin> = pins.clone();
    pins.retain(|p| !nets.contains(&p.net));
    let mut joined = BTreeSet::new();
    for (net, members, pads) in groups.values() {
        let net = *net;
        if members
            .iter()
            .any(|&x| items[x].via && items[x].mask.count_ones() as usize == g.layers)
        {
            reached.extend(pads.iter().copied());
        }
        joined.extend(pads.iter().copied());
        let mut sites = vec![];
        for &x in members {
            let it = &items[x];
            let radius = (it.half - 5_000).clamp(0, 80_000).max(STEP * 3 / 4);
            let open: Vec<Pt> = if it.via {
                if degree[x][0] <= 1 {
                    vec![it.pts[0]]
                } else {
                    vec![]
                }
            } else {
                [(0, it.pts[0]), (1, *it.pts.last().unwrap())]
                    .into_iter()
                    .filter(|&(e, _)| degree[x][e] == 0)
                    .map(|(_, p)| p)
                    .collect()
            };
            for p in open {
                let found = access(&planes[plane[net as usize]], net, p, it.mask, radius);
                // An on-grid end is its own site; otherwise keep a handful of
                // the nearest sites and remember the exact end.
                let exact = found.iter().filter(|&&s| g.xy(s % g.n) == p).count();
                for &s in found.iter().take(if exact > 0 { exact } else { 4 }) {
                    snaps.entry(s).or_insert(p);
                    sites.push(s);
                }
            }
        }
        if sites.is_empty() {
            // A closed group: allow a branch anywhere along its copper.
            for &x in members {
                let it = &items[x];
                let radius = (it.half - 5_000).clamp(0, 80_000).max(STEP * 3 / 4);
                let mut walk = vec![it.pts[0]];
                for w in it.pts.windows(2) {
                    let len = ((w[1][0] - w[0][0]) as f64).hypot((w[1][1] - w[0][1]) as f64);
                    let n = (len / STEP as f64).ceil().max(1.) as i64;
                    for k in 1..=n {
                        walk.push([0, 1].map(|j| w[0][j] + (w[1][j] - w[0][j]) * k / n));
                    }
                }
                // Interior branches end inside the copper and need no snap.
                for p in walk {
                    if let Some(&s) =
                        access(&planes[plane[net as usize]], net, p, it.mask, radius).first()
                    {
                        sites.push(s)
                    }
                }
            }
            for &pi in pads {
                if let Some(pin) = old.iter().find(|p| p.pad == Some(pi)) {
                    sites.extend(pin.sites.iter().copied());
                }
            }
        }
        sites.sort_unstable();
        sites.dedup();
        ensure!(
            !sites.is_empty() && pins.len() < 2048,
            "inaccessible or excessive fixed copper on {}",
            d.pads
                .iter()
                .find(|p| ids.get(&p.net) == Some(&net))
                .map_or("", |p| p.net.as_str())
        );
        pins.push(Pin {
            terminal: String::new(),
            pad: None,
            net,
            center: sites[0] % g.n,
            sites,
        });
    }
    // Pads of those nets without copper stay individual terminals.
    for p in old {
        if nets.contains(&p.net) && p.pad.is_some_and(|i| !joined.contains(&i)) {
            pins.push(p);
        }
    }
    snaps.retain(|&s, p| g.xy(s % g.n) != *p);
    Ok(Kept {
        report: json!({"segments":segments,"vias":vias,"arcs":arcs,"off_grid":off_grid,"copper_graphics":graphics}),
        snaps,
        reached,
    })
}
