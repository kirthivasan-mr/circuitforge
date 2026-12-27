//! Join a pour that tracks have cut into pieces. The pieces are KiCad's own
//! fill regions. Pieces, pads, tracks and vias of the net that touch form a
//! group. From the largest group the cheapest way to another one is searched on
//! the routing grid, which knows every clearance, hole, edge and keepout. That
//! is mostly one via where two pieces lie over each other, else a short track.
use super::*;
use crate::board::{ipc, zone};

/// What a via costs here: as much as 0.6 mm of track.
const VIA_PRICE: u32 = 120;
/// A new via stands this far inside a piece, in grid steps, where it can.
const DEEP: isize = 5;
/// No joining track is thinner than this, in nm.
const THIN: i64 = 200_000;
const MOST_JOINS: usize = 64;

struct Piece<'a> {
    shape: ipc::Shape<'a>,
    pour: bool,
}

/// Two shapes meet. A pour has thousands of edges, so only those near the
/// other shape are compared.
fn touch(a: &ipc::Shape, b: &ipc::Shape) -> bool {
    let near = |s: &ipc::Shape, o: &ipc::Shape| -> Vec<([f64; 2], [f64; 2])> {
        let by = s.r + 1e-6;
        s.edges()
            .filter(|(p, q)| {
                (0..2).all(|i| p[i].min(q[i]) - by <= o.hi[i] && p[i].max(q[i]) + by >= o.lo[i])
            })
            .collect()
    };
    let (mine, others) = (near(a, b), near(b, a));
    let reach = a.r + b.r + 1e-6;
    mine.iter().any(|&(p, q)| {
        others
            .iter()
            .any(|&(r, s)| ipc::between(p, q, r, s) <= reach)
    }) || a.closed && zone::inside_f(b.points[0], &a.points)
        || b.closed && zone::inside_f(a.points[0], &b.points)
}
/// Groups of copper that touch, as lists of indices into `pieces`.
fn groups(pieces: &[Piece]) -> Vec<Vec<usize>> {
    let mut root: Vec<usize> = (0..pieces.len()).collect();
    fn top(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    for (i, a) in pieces.iter().enumerate() {
        for (j, b) in pieces[..i].iter().enumerate() {
            let same = |x: Option<&str>, y: Option<&str>| x.is_none() || y.is_none() || x == y;
            if !same(a.shape.layer, b.shape.layer) || !a.shape.close(&b.shape, 1e-6) {
                continue;
            }
            let (p, q) = (top(&mut root, i), top(&mut root, j));
            if p != q && touch(&a.shape, &b.shape) {
                root[p] = q
            }
        }
    }
    let mut out = BTreeMap::<usize, Vec<usize>>::new();
    for i in 0..pieces.len() {
        out.entry(top(&mut root, i)).or_default().push(i)
    }
    out.into_values()
        // A loose end of a track is no part of the circuit.
        .filter(|g| g.iter().any(|&i| pieces[i].pour || pieces[i].shape.pad))
        .collect()
}

impl Grid {
    /// Cells whose centre lies in a closed outline, by scan line.
    fn within(&self, outline: &[[f64; 2]]) -> Vec<usize> {
        let mut out = vec![];
        let step = STEP as f64 / 1e6;
        let from = self.origin.map(|v| v as f64 / 1e6);
        let rows = self.n / self.w;
        let mut cuts: Vec<Vec<f64>> = vec![vec![]; rows];
        for (a, b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
            let (low, high) = if a[1] < b[1] { (a, b) } else { (b, a) };
            let first = ((low[1] - from[1]) / step).floor().max(-1.) as i64 + 1;
            for r in first.max(0)..rows as i64 {
                let y = from[1] + r as f64 * step;
                if y > high[1] {
                    break;
                }
                if (a[1] > y) != (b[1] > y) {
                    cuts[r as usize].push(a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
                }
            }
        }
        for (r, mut xs) in cuts.into_iter().enumerate() {
            xs.sort_by(f64::total_cmp);
            for span in xs.as_chunks::<2>().0 {
                let lo = ((span[0] - from[0]) / step).ceil().max(0.) as usize;
                let hi = ((span[1] - from[0]) / step)
                    .floor()
                    .min((self.w - 1) as f64);
                if hi >= 0. {
                    out.extend((lo..=hi as usize).map(|c| r * self.w + c));
                }
            }
        }
        out
    }
}

/// Every pour that is in pieces, each with the copper edit that joins it.
/// `board` holds KiCad's fill.
pub fn stitch(board: &str, settings: &Value) -> Result<Vec<Value>> {
    let b = root(board)?;
    let mut fills = vec![];
    for z in b.all("zone").filter(|z| z.all("keepout").next().is_none()) {
        for f in z.all("filled_polygon") {
            let points = zone::polygon(f);
            if points.len() > 2 {
                let layer = Some(f.field("layer"));
                fills.push(ipc::Shape::new(
                    zone::net_name(&b, z),
                    layer,
                    points,
                    true,
                    0.,
                ));
            }
        }
    }
    let nets: BTreeSet<&str> = fills
        .iter()
        .map(|f| f.net)
        .filter(|n| !n.is_empty())
        .collect();
    if nets.is_empty() {
        return Ok(vec![]);
    }
    let mut cut = vec![];
    for &net in &nets {
        let mine = |s: &ipc::Shape| s.net == net;
        let pours = fills.iter().filter(|s| mine(s)).map(|s| Piece {
            shape: ipc::Shape::new(s.net, s.layer, s.points.clone(), true, 0.),
            pour: true,
        });
        let rest = ipc::copper(&b)?.into_iter().filter(mine);
        let pieces: Vec<Piece> = pours
            .chain(rest.map(|shape| Piece { shape, pour: false }))
            .collect();
        let found = groups(&pieces);
        // Open pads alone are the business of the router.
        let poured = |g: &Vec<usize>| g.iter().any(|&i| pieces[i].pour);
        if found.len() > 1 && found.iter().any(poured) {
            cut.push((net, pieces, found));
        }
    }
    if cut.is_empty() {
        return Ok(vec![]);
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    // A board that the router cannot read still gets its findings.
    let ready = setup(board, settings, None, deadline).ok();
    let mut thin = None;
    Ok(cut
        .into_iter()
        .map(|(net, pieces, found)| {
            let count = found.len();
            let at = found
                .iter()
                .min_by_key(|g| g.len())
                .map(|g| pieces[g[0]].shape.points[0].map(|v| (v * 1e6).round() as i64));
            let mut joined = ready
                .as_ref()
                .and_then(|s| join(s, &fills, net, &pieces, &found, deadline))
                .unwrap_or_default();
            // A gap may be too narrow for the usual track, but not for the
            // narrowest one that the board allows.
            if let Some(s) = ready.as_ref().filter(|_| !joined.shut.is_empty()) {
                let width = s.d.least.max(THIN);
                let slim = thin
                    .get_or_insert_with(|| setup(board, settings, Some(width), deadline).ok())
                    .as_ref()
                    .filter(|_| width < class(&s.d, net).width)
                    .and_then(|s| join(s, &fills, net, &pieces, &found, deadline));
                if let Some(slim) = slim.filter(|j| j.joins > joined.joins) {
                    joined = slim
                }
            }
            let left = count - 1 - joined.joins;
            let shut = joined.shut.len();
            let at = joined.shut.first().copied().or(at);
            let mut text = format!("The {net} copper is in {count} pieces that do not touch.");
            if joined.joins > 0 {
                text += &format!(" The fix joins them with {} via(s)", joined.vias.len());
                if joined.runs > 0 {
                    text += &format!(" and {} short track(s)", joined.runs);
                }
                text += if left > 0 { ", but not all." } else { "." };
            }
            if let Some(at) = joined.shut.first() {
                let [x, y] = at.map(|v| v as f64 / 1e6);
                text += &format!(" {shut} cannot be reached, the first at {x:.2}, {y:.2} mm. Move tracks or parts away from there, or connect it by hand.");
            }
            if left > shut {
                text += &format!(" No fix was worked out for {} of them.", left - shut);
            }
            let mut out =
                json!({"kind":"split_pour","net":net,"xy_nm":at,"pieces":count,"message":text});
            if joined.joins > 0 {
                out["fix"] = json!({"copper":{"vias":joined.vias,"tracks":joined.tracks}});
            }
            if left > 0 {
                out["left"] = json!(left);
            }
            out
        })
        .collect())
}

#[derive(Default)]
struct Joined {
    vias: Vec<Value>,
    /// Straight pieces, as a copper edit takes them.
    tracks: Vec<Value>,
    /// Tracks as a person counts them.
    runs: usize,
    joins: usize,
    /// A place in every group that nothing can reach.
    shut: Vec<Pt>,
}
/// The vias and tracks that join the groups.
fn join(
    s: &Setup,
    fills: &[ipc::Shape],
    net: &str,
    pieces: &[Piece],
    found: &[Vec<usize>],
    deadline: Instant,
) -> Option<Joined> {
    let id = *s.ids.get(net)?;
    let g = &s.g;
    let k = s.plane[id as usize];
    let mut cells = s.base[k].clone();
    let layer_of = |name: &str| LAYERS[..g.layers].iter().position(|l| *l == name);
    // A track or via through the pour of another net would cut that one.
    for f in fills.iter().filter(|f| f.net != net) {
        let l = layer_of(f.layer?)?;
        for i in g.within(&f.points) {
            cells[i].track[l] = WALL;
            cells[i].via = WALL;
        }
    }
    let sites = |i: usize| -> Vec<usize> {
        let p = &pieces[i].shape;
        let layers: Vec<usize> = match p.layer {
            Some(name) => layer_of(name).into_iter().collect(),
            None => (0..g.layers).collect(),
        };
        let inside: Vec<usize> = if pieces[i].pour {
            let all = g.within(&p.points);
            let mut set = vec![false; g.n];
            for &c in &all {
                set[c] = true
            }
            let w = g.w as isize;
            let deep: Vec<usize> = all
                .iter()
                .copied()
                .filter(|&c| {
                    [1, -1, w, -w, w + 1, w - 1, 1 - w, -1 - w]
                        .iter()
                        .all(|d| set.get(c.wrapping_add_signed(d * DEEP)) == Some(&true))
                })
                .collect();
            if deep.is_empty() { all } else { deep }
        } else {
            let [lo, hi] = [p.lo, p.hi].map(|v| v.map(|v| (v * 1e6) as i64));
            g.rect(lo, hi, 0)
                .filter(|&c| {
                    let at = g.xy(c).map(|v| v as f64 / 1e6);
                    // Well on the copper, so that a track end holds.
                    let dot = ipc::Shape::new(net, None, vec![at], false, 0.);
                    p.apart(&dot) <= 1e-6
                })
                .collect()
        };
        inside
            .into_iter()
            .flat_map(|c| layers.iter().map(move |l| l * g.n + c))
            .filter(|&c| accepts(cells[c % g.n].track[c / g.n], id))
            .collect()
    };
    // Cells of every group that is still apart, and a place in it.
    let mut open: Vec<(Vec<usize>, Pt)> = found
        .iter()
        .map(|group| {
            let first = pieces[group[0]].shape.points[0].map(|v| (v * 1e6).round() as i64);
            let cells: Vec<usize> = group.iter().flat_map(|&i| sites(i)).collect();
            let at = cells.get(cells.len() / 2).map_or(first, |c| g.xy(c % g.n));
            (cells, at)
        })
        .collect();
    let mut search = Search::new(g.n * g.layers, deadline);
    search.via_cost = VIA_PRICE;
    let mut out = Copper {
        routes: vec![],
        vias: vec![],
        widened: 0,
        via: s.d.classes[0].via,
        drill: s.d.classes[0].drill,
        via_sizes: BTreeMap::new(),
        zones: vec![],
    };
    let c = class(&s.d, net);
    let mut joins = 0;
    let mut shut = vec![];
    // From the smallest group to whatever is nearest.
    while open.len() > 1 && joins < MOST_JOINS {
        let least = (0..open.len()).min_by_key(|&i| open[i].0.len())?;
        let (mut group, at) = open.swap_remove(least);
        let targets: Vec<usize> = open.iter().flat_map(|o| o.0.iter().copied()).collect();
        if group.is_empty() || targets.is_empty() {
            shut.push(at);
            continue;
        }
        let price = |at: usize, layer: Option<usize>| {
            let c = &cells[at];
            accepts(layer.map_or(c.via, |l| c.track[l]), id).then_some(0)
        };
        let path = match search.walk(g, price, &group, &targets, 0, g.n * g.layers) {
            Ok(Some(path)) => path,
            Ok(None) => {
                shut.push(at);
                continue;
            }
            // Out of time: what is joined so far is still worth sending.
            Err(_) => break,
        };
        let ends = [path[0], path[path.len() - 1]];
        let hit = open
            .iter()
            .position(|o| o.0.iter().any(|v| ends.contains(v)))?;
        emit(g, &mut out, &path, net, c.width, &Snaps::new());
        // Two holes of one net need their distance as well.
        for w in path.windows(2).filter(|w| w[0] / g.n != w[1] / g.n) {
            let p = g.xy(w[1] % g.n);
            let far = c.via + 2_000;
            for i in g.rect(p, p, far) {
                let q = g.xy(i);
                if sq(q[0] - p[0]) + sq(q[1] - p[1]) < sq(far) {
                    cells[i].via = WALL
                }
            }
        }
        group.extend(&path);
        open[hit].0.append(&mut group);
        joins += 1;
    }
    let vias = out
        .vias
        .iter()
        .map(|(n, p)| json!({"net":n,"xy_nm":p,"size_nm":c.via,"drill_nm":c.drill}))
        .collect();
    let tracks = out
        .routes
        .iter()
        .flat_map(|r| r.points.windows(2).map(move |w| (r, w)))
        .map(|(r, w)| json!({"net":r.net,"layer":r.layer,"width_nm":r.width_nm,"points":w}))
        .collect();
    Some(Joined {
        vias,
        tracks,
        runs: out.routes.len(),
        joins,
        shut,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A front pour that a track cuts in two, with or without one on the back.
    fn cut(back: bool, more: &str) -> String {
        let fill = |layer: &str, x: [f64; 2]| {
            format!(
                r#"(filled_polygon (layer "{layer}")(pts(xy {a} 1)(xy {b} 1)(xy {b} 9)(xy {a} 9)))"#,
                a = x[0],
                b = x[1]
            )
        };
        let zone = |layer: &str, fills: String| {
            format!(
                r#"(zone (net 1)(net_name "GND")(layer "{layer}")(connect_pads yes (clearance 0.2))(polygon(pts(xy 1 1)(xy 19 1)(xy 19 9)(xy 1 9))){fills})"#
            )
        };
        let front = zone("F.Cu", fill("F.Cu", [1., 9.6]) + &fill("F.Cu", [10.4, 19.]));
        let rear = if back {
            zone("B.Cu", fill("B.Cu", [1., 19.]))
        } else {
            String::new()
        };
        format!(
            r#"(kicad_pcb (version 20241229)(layers (0 "F.Cu" signal)(2 "B.Cu" signal))
            (gr_rect(start 0 0)(end 20 10)(layer "Edge.Cuts"))(net 1 "GND")(net 2 "S")
            (footprint "A"(layer "F.Cu")(at 0 0)
            (pad "1" smd rect(at 3 5)(size 1 1)(layers "F.Cu")(net 1 "GND"))
            (pad "2" smd rect(at 17 5)(size 1 1)(layers "F.Cu")(net 1 "GND"))
            (pad "3" smd rect(at 10 0.8)(size 0.3 0.3)(layers "F.Cu")(net 2 "S"))
            (pad "4" smd rect(at 10 9.2)(size 0.3 0.3)(layers "F.Cu")(net 2 "S")))
            (segment (start 10 0.8)(end 10 9.2)(width 0.2)(layer "F.Cu")(net 2))
            {front}{rear}{more})"#
        )
    }
    fn only(board: &str) -> Value {
        let found = stitch(board, &Value::Null).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        found[0].clone()
    }
    #[test]
    fn vias_join_the_pieces_through_the_other_layer() {
        let found = only(&cut(true, ""));
        assert_eq!(found["pieces"], 3);
        let copper = &found["fix"]["copper"];
        assert_eq!(copper["vias"].as_array().unwrap().len(), 2, "{found}");
        assert_eq!(copper["tracks"], json!([]));
        assert!(found["left"].is_null());
        // One via in each half of the front, well away from the track.
        let x: Vec<i64> = copper["vias"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["xy_nm"][0].as_i64().unwrap())
            .collect();
        assert!(x.iter().any(|&x| x < 9_400_000) && x.iter().any(|&x| x > 10_600_000));
    }
    #[test]
    fn a_short_track_goes_under_the_cut_without_a_second_pour() {
        let found = only(&cut(false, ""));
        assert_eq!(found["pieces"], 2);
        let copper = &found["fix"]["copper"];
        assert_eq!(copper["vias"].as_array().unwrap().len(), 2, "{found}");
        let tracks = copper["tracks"].as_array().unwrap();
        assert!(!tracks.is_empty() && tracks.iter().any(|t| t["layer"] == "B.Cu"));
    }
    #[test]
    fn a_whole_pour_and_a_blocked_one_get_no_fix() {
        let via = |x: f64| {
            format!(r#"(via (at {x} 5)(size 0.6)(drill 0.3)(layers "F.Cu" "B.Cu")(net 1))"#)
        };
        let whole = cut(true, &(via(5.) + &via(15.)));
        assert_eq!(stitch(&whole, &Value::Null).unwrap(), Vec::<Value>::new());
        let keepout = r#"(zone (layers "F&B.Cu")(keepout(tracks not_allowed)(vias not_allowed))(polygon(pts(xy 0 0)(xy 20 0)(xy 20 10)(xy 0 10))))"#;
        let found = only(&cut(true, keepout));
        assert!(found["fix"].is_null() && found["left"] == 2, "{found}");
    }
}
