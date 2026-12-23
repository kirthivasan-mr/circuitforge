//! Interactive shove. A track drawn by the user (or an agent) is committed as
//! fixed copper. Other-net tracks and vias that violate clearance with it are
//! ripped up and their nets are rerouted around it by the incremental router,
//! starting from the cut ends, so displaced copper hugs the new track. When
//! that cannot close every connection, neighbouring copper within a growing
//! radius is ripped as well (a cascading shove) for a bounded number of rounds.
//! Pads, board edges and keepouts are never moved: a route through them fails.
use super::*;
use crate::board::edit_pcb;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Shove {
    /// The new track: one layer, or F.Cu/B.Cu with through vias at interior points.
    pub route: Route,
    /// Cascade rounds after the first rip-up, 0 to 4. Default 3.
    #[serde(default)]
    pub rounds: Option<u32>,
}

struct Piece<'a> {
    node: &'a Node<'a>,
    net: String,
    mask: u8,
    pts: Vec<Pt>,
    half: i64,
}

fn seg_seg(a: Pt, b: Pt, c: Pt, d: Pt) -> f64 {
    let cross = |o: Pt, p: Pt, q: Pt| {
        (p[0] - o[0]) as f64 * (q[1] - o[1]) as f64 - (p[1] - o[1]) as f64 * (q[0] - o[0]) as f64
    };
    let (d1, d2, d3, d4) = (
        cross(c, d, a),
        cross(c, d, b),
        cross(a, b, c),
        cross(a, b, d),
    );
    if d1 * d2 < 0. && d3 * d4 < 0. {
        return 0.;
    }
    seg(a, c, d)
        .min(seg(b, c, d))
        .min(seg(c, a, b))
        .min(seg(d, a, b))
}
fn poly_gap(a: &[Pt], b: &[Pt]) -> f64 {
    let pairs = |v: &[Pt]| -> Vec<(Pt, Pt)> {
        if v.len() == 1 {
            vec![(v[0], v[0])]
        } else {
            v.windows(2).map(|w| (w[0], w[1])).collect()
        }
    };
    let (x, y) = (pairs(a), pairs(b));
    x.iter()
        .flat_map(|p| y.iter().map(move |q| seg_seg(p.0, p.1, q.0, q.1)))
        .fold(f64::INFINITY, f64::min)
}

pub fn shove(
    board: &str,
    settings: &Value,
    request: &Shove,
    passes: u32,
    timeout: Duration,
    mut uuid: impl FnMut() -> Result<String>,
) -> Result<(String, Copper, Value)> {
    let begin = Instant::now();
    let r = &request.route;
    let rounds = request.rounds.unwrap_or(3);
    ensure!(rounds <= 4, "shove rounds range from 0 to 4");
    let d = specctra::geometry::<false>(board, settings, None).context("unsupported_for_shove")?;
    ensure!(
        d.pads.iter().any(|p| p.net == r.net),
        "shove route needs a net with pads"
    );
    let mine = class(&d, &r.net);
    ensure!(
        r.width_nm >= mine.width.min(d.width),
        "shove route narrower than its net class"
    );
    // The new copper, per layer, as polylines; vias as points on every layer.
    let mut layer = r.layer.as_str();
    let mut runs: Vec<(u8, Vec<Pt>, i64)> = vec![];
    let mut current = vec![r.points[0]];
    let bit = |name: &str| -> Result<u8> {
        Ok(1 << LAYERS[..d.layer_count]
            .iter()
            .position(|&l| l == name)
            .context("shove layer not in the stack")?)
    };
    for (i, p) in r.points.iter().enumerate().skip(1) {
        current.push(*p);
        if let Some(v) = r.vias.iter().find(|v| v.point == i) {
            runs.push((
                bit(layer)?,
                std::mem::replace(&mut current, vec![*p]),
                r.width_nm / 2,
            ));
            runs.push((u8::MAX, vec![*p], v.size_nm / 2));
            layer = if layer == "F.Cu" { "B.Cu" } else { "F.Cu" };
        }
    }
    runs.push((bit(layer)?, current, r.width_nm / 2));
    // Pads and the board edge are not shoveable.
    for (mask, pts, half) in &runs {
        for pad in d
            .pads
            .iter()
            .filter(|p| p.net != r.net && p.mask & mask != 0)
        {
            let c = mine.clearance.max(class(&d, &pad.net).clearance);
            let lo = [0, 1].map(|k| pad.lo[k] - half - c);
            let hi = [0, 1].map(|k| pad.hi[k] + half + c);
            for w in pts
                .windows(2)
                .chain(std::iter::once(&pts[..1]).filter(|_| pts.len() == 1))
            {
                let (a, b) = (w[0], *w.last().unwrap());
                let len = ((b[0] - a[0]) as f64).hypot((b[1] - a[1]) as f64);
                let n = (len / 10_000.).ceil().max(1.) as i64;
                for k in 0..=n {
                    let q = [0, 1].map(|j| a[j] + (b[j] - a[j]) * k / n);
                    if (0..2).all(|j| (lo[j]..=hi[j]).contains(&q[j]))
                        && distance(q, pad) < half + c
                    {
                        anyhow::bail!(
                            "shove route collides with pad {} ({}); pads are not moved",
                            pad.terminal,
                            pad.net
                        );
                    }
                }
            }
        }
        for l in &d.outline {
            for (a, b) in l.iter().zip(l.iter().cycle().skip(1)) {
                ensure!(
                    poly_gap(pts, &[*a, *b]) >= (d.edge + half) as f64,
                    "shove route violates board edge clearance"
                );
            }
        }
    }
    let b = root(board)?;
    let net_name = |n: &Node| -> String {
        let code = n.field("net");
        if b.named_nets() {
            return code.to_owned();
        }
        b.all("net")
            .find(|x| x.arg(1) == code)
            .map_or(String::new(), |x| x.arg(2).to_owned())
    };
    let mut pieces = vec![];
    for n in b
        .kids
        .iter()
        .filter(|n| matches!(n.tag(), "segment" | "arc" | "via"))
    {
        let net = net_name(n);
        if n.tag() == "via" {
            pieces.push(Piece {
                node: n,
                net,
                mask: u8::MAX,
                pts: vec![pos(n.all("at").next().context("via at")?)?],
                half: nm(n.field("size"))? / 2,
            });
            continue;
        }
        let Ok(mask) = bit(n.field("layer")) else {
            continue;
        };
        let start = pos(n.all("start").next().context("track start")?)?;
        let mut pts = vec![start];
        if n.tag() == "arc" {
            pts.extend(crate::board::outline::arc(
                start,
                pos(n.all("mid").next().context("arc mid")?)?,
                pos(n.all("end").next().context("arc end")?)?,
            )?);
        } else {
            pts.push(pos(n.all("end").next().context("track end")?)?);
        }
        pieces.push(Piece {
            node: n,
            net,
            mask,
            pts,
            half: nm(n.field("width"))? / 2,
        });
    }
    let gap_to_route = |p: &Piece| -> f64 {
        runs.iter()
            .filter(|(m, _, _)| m & p.mask != 0)
            .map(|(_, pts, half)| poly_gap(pts, &p.pts) - *half as f64)
            .fold(f64::INFINITY, f64::min)
    };
    let need = |p: &Piece| (p.half + mine.clearance.max(class(&d, &p.net).clearance)) as f64;
    let mut last_error = String::new();
    for round in 0..=rounds {
        // Round 0 rips direct conflicts; later rounds widen the ripple.
        let ripple = round as f64 * 600_000.;
        let ripped: Vec<&Piece> = pieces
            .iter()
            .filter(|p| p.net != r.net && gap_to_route(p) < need(p) + ripple)
            .collect();
        let mut patches = vec![];
        for p in &ripped {
            patches.push((p.node.r.clone(), String::new()));
        }
        let cleared = crate::board::edit::apply(board, patches)?;
        let with_route = edit_pcb(&cleared, &[], std::slice::from_ref(r), &[], &mut uuid)?;
        let remaining = timeout.saturating_sub(begin.elapsed());
        ensure!(!remaining.is_zero(), "shove timeout");
        let nets: BTreeSet<&str> = ripped.iter().map(|p| p.net.as_str()).collect();
        let segs = ripped.iter().filter(|p| p.node.tag() != "via").count();
        let vias = ripped.len() - segs;
        match constrained(
            &with_route,
            settings,
            None,
            passes,
            remaining,
            &Constraints::default(),
        ) {
            Ok((copper, report)) if report["missed"].as_array().is_some_and(Vec::is_empty) => {
                let summary = json!({"round":round,"ripped_segments":segs,"ripped_vias":vias,"shoved_nets":nets,"route":{"net":r.net,"layer":r.layer,"points":r.points.len()},"reroute":report});
                return Ok((with_route, copper, summary));
            }
            Ok((_, report)) => {
                last_error = format!(
                    "{} connections left open",
                    report["missed"].as_array().map_or(0, Vec::len)
                )
            }
            Err(e) if e.to_string() == "no nets to route" && ripped.is_empty() => {
                let copper = Copper {
                    widened: 0,
                    via: d.classes[0].via,
                    drill: d.classes[0].drill,
                    via_sizes: BTreeMap::new(),
                    zones: vec![],
                    routes: vec![],
                    vias: vec![],
                };
                let summary = json!({"round":round,"ripped_segments":0,"ripped_vias":0,"shoved_nets":[],"route":{"net":r.net,"layer":r.layer,"points":r.points.len()},"reroute":null});
                return Ok((with_route, copper, summary));
            }
            Err(e) => last_error = e.to_string(),
        }
        if begin.elapsed() >= timeout {
            break;
        }
    }
    anyhow::bail!("shove could not reconnect displaced copper: {last_error}")
}
