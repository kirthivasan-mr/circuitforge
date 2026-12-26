//! Tracks and vias that follow a moved footprint, as `ui/copper.js` does while a
//! part is dragged. Copper on the part's pads moves with it, the next corner
//! absorbs the difference with a straight and a 45 degree piece, and everything
//! else keeps its place.
use super::copper::{CopperEdit, TrackEdit, ViaEdit};
use super::*;
use std::collections::BTreeSet;

type Pt = [i64; 2];

struct Pad<'a> {
    net: &'a str,
    at: Pt,
    half: [f64; 2],
    /// Board angle in radians.
    angle: f64,
    through: bool,
}
impl Pad<'_> {
    fn holds(&self, p: Pt) -> bool {
        let [u, v] = [0, 1].map(|i| (p[i] - self.at[i]) as f64);
        let (s, c) = self.angle.sin_cos();
        (u * c + v * s).abs() <= self.half[0] + 1. && (v * c - u * s).abs() <= self.half[1] + 1.
    }
}
struct Part<'a> {
    layer: &'a str,
    pads: Vec<Pad<'a>>,
}
struct Track<'a> {
    id: &'a str,
    net: &'a str,
    layer: &'a str,
    width: i64,
    ends: [Pt; 2],
    /// Curves, locked and grouped copper are not redrawn.
    fixed: bool,
}
struct Hole<'a> {
    id: &'a str,
    net: &'a str,
    at: Pt,
    fixed: bool,
}
fn part<'a>(b: &Node<'a>, f: &Node<'a>) -> Result<Part<'a>> {
    let at = f.all("at").next().context("missing pose")?;
    let origin = pos(at)?;
    let angle = |n: &Node| n.arg(3).parse::<f64>().unwrap_or(0.).to_radians();
    // KiCad angles turn counterclockwise with y pointing down.
    let (s, c) = (-angle(at)).sin_cos();
    let mut pads = vec![];
    for p in f.all("pad") {
        let net = zone::net_name(b, p);
        let (Some(pose), Some(size)) = (p.all("at").next(), p.all("size").next()) else {
            continue;
        };
        if net.is_empty() {
            continue;
        }
        let [x, y] = pos(pose)?.map(|v| v as f64);
        pads.push(Pad {
            net,
            at: [
                origin[0] + (x * c - y * s).round() as i64,
                origin[1] + (x * s + y * c).round() as i64,
            ],
            half: pos(size)?.map(|v| v as f64 / 2.),
            angle: -angle(pose),
            through: p.arg(2).contains("thru"),
        });
    }
    Ok(Part {
        layer: f.field("layer"),
        pads,
    })
}
/// Strictly between the ends of a segment, within a nanometre or two.
fn inside([a, b]: [Pt; 2], p: Pt) -> bool {
    let d = [0, 1].map(|i| (b[i] - a[i]) as f64);
    let q = [0, 1].map(|i| (p[i] - a[i]) as f64);
    let len = d[0].hypot(d[1]);
    let t = (q[0] * d[0] + q[1] * d[1]) / len;
    (q[0] * d[1] - q[1] * d[0]).abs() / len <= 2. && t > 2. && t < len - 2.
}
/// Where a pad touches a track: the point nearest to the pad's middle.
fn on_track(pad: &Pad, [a, b]: [Pt; 2]) -> Option<Pt> {
    let d = [0, 1].map(|i| (b[i] - a[i]) as f64);
    let q = [0, 1].map(|i| (pad.at[i] - a[i]) as f64);
    let t = ((q[0] * d[0] + q[1] * d[1]) / (d[0] * d[0] + d[1] * d[1])).clamp(0., 1.);
    let p = [0, 1].map(|i| a[i] + (d[i] * t).round() as i64);
    pad.holds(p).then_some(p)
}
/// A 45 degree piece from `a`, then a straight one to `b`.
fn bend(a: Pt, b: Pt) -> Vec<Pt> {
    let d = [0, 1].map(|i| b[i] - a[i]);
    let k = d[0].abs().min(d[1].abs());
    let mut out = vec![a];
    for p in [[0, 1].map(|i| a[i] + d[i].signum() * k), b] {
        if out.last() != Some(&p) {
            out.push(p);
        }
    }
    out
}
/// From a held point to a moved one, leaving along the old track where possible.
fn follow(held: Pt, to: Pt, old: Pt) -> Vec<Pt> {
    let diagonal = bend(held, to);
    let mut straight = bend(to, held);
    straight.reverse();
    let turn = |p: &[Pt]| {
        let Some(b) = p.get(1) else { return 0. };
        let v = [0, 1].map(|i| (b[i] - p[0][i]) as f64);
        let o = [0, 1].map(|i| (old[i] - p[0][i]) as f64);
        (v[0] * o[0] + v[1] * o[1]) / v[0].hypot(v[1])
    };
    if turn(&straight) > turn(&diagonal) {
        straight
    } else {
        diagonal
    }
}

/// The copper changes that keep a footprint connected when it moves to `xy` and
/// makes `turns` counterclockwise quarter turns. Apply them before the move.
pub fn carry(s: &str, id: &str, xy: Pt, turns: u8) -> Result<CopperEdit> {
    let b = root(s)?;
    let f = b
        .all("footprint")
        .find(|f| f.field("uuid") == id)
        .context("unknown footprint")?;
    let origin = pos(f.all("at").next().context("missing pose")?)?;
    let shift = |p: Pt| -> Pt {
        let [u, v] = [p[0] - origin[0], p[1] - origin[1]];
        let [u, v] = match turns % 4 {
            0 => [u, v],
            1 => [v, -u],
            2 => [-u, -v],
            _ => [-v, u],
        };
        [xy[0] + u, xy[1] + v]
    };
    let own = part(&b, f)?;
    let nets: BTreeSet<&str> = own.pads.iter().map(|p| p.net).collect();
    let others = b
        .all("footprint")
        .filter(|o| o.field("uuid") != id)
        .map(|o| part(&b, o))
        .collect::<Result<Vec<_>>>()?;
    let locked = super::copper::fixed_ids(&b);
    let fixed = |n: &Node| n.field("uuid").is_empty() || locked.contains(n.field("uuid"));
    let mut tracks = vec![];
    for t in b.all("segment").chain(b.all("arc")) {
        let net = zone::net_name(&b, t);
        if !nets.contains(net) {
            continue;
        }
        let end = |k: &str| pos(t.all(k).next().context("track end")?);
        tracks.push(Track {
            id: t.field("uuid"),
            net,
            layer: t.field("layer"),
            width: nm(t.field("width"))?,
            ends: [end("start")?, end("end")?],
            fixed: fixed(t) || t.tag() == "arc",
        });
    }
    let mut vias = vec![];
    for v in b.all("via") {
        let net = zone::net_name(&b, v);
        if nets.contains(net) {
            vias.push(Hole {
                id: v.field("uuid"),
                net,
                at: pos(v.all("at").next().context("via position")?)?,
                fixed: fixed(v),
            });
        }
    }
    let mut out = CopperEdit::default();
    let mut joined = BTreeSet::new();
    let mut bridge = |out: &mut CopperEdit, net: &str, layer: &str, width: i64, at: Pt| {
        if !joined.insert((net.to_owned(), layer.to_owned(), at)) {
            return;
        }
        for w in bend(at, shift(at)).windows(2) {
            out.tracks.push(TrackEdit {
                net: Some(net.to_owned()),
                layer: Some(layer.to_owned()),
                width_nm: Some(width),
                points: Some([w[0], w[1]]),
                ..Default::default()
            });
        }
    };
    let on_pad = |p: Pt, net: &str| own.pads.iter().any(|d| d.net == net && d.holds(p));
    let mut riding = vec![];
    for v in vias.iter().filter(|v| on_pad(v.at, v.net)) {
        if v.fixed {
            let width = tracks
                .iter()
                .find(|t| t.net == v.net && t.ends.contains(&v.at))
                .map_or(250_000, |t| t.width);
            bridge(&mut out, v.net, own.layer, width, v.at);
            continue;
        }
        riding.push(v);
        if shift(v.at) != v.at {
            out.vias.push(ViaEdit {
                id: Some(v.id.to_owned()),
                xy_nm: Some(shift(v.at)),
                ..Default::default()
            });
        }
    }
    for g in &tracks {
        let mine: Vec<&Pad> = own
            .pads
            .iter()
            .filter(|p| p.net == g.net && (p.through || own.layer == g.layer))
            .collect();
        let moves = |p: Pt| {
            mine.iter().any(|d| d.holds(p)) || riding.iter().any(|v| v.net == g.net && v.at == p)
        };
        if g.fixed {
            for at in g.ends.into_iter().filter(|p| moves(*p)) {
                bridge(&mut out, g.net, g.layer, g.width, at);
            }
            continue;
        }
        let mut middle: Vec<(Pt, bool)> = vec![];
        for d in &mine {
            if !g.ends.iter().any(|e| d.holds(*e)) {
                middle.extend(on_track(d, g.ends).map(|p| (p, true)));
            }
        }
        for v in &riding {
            if v.net == g.net && inside(g.ends, v.at) {
                middle.push((v.at, true));
            }
        }
        if middle.is_empty() && !g.ends.iter().any(|p| moves(*p)) {
            continue;
        }
        // Copper that stays holds the track where it joins it.
        let held = tracks
            .iter()
            .filter(|o| o.id != g.id && o.net == g.net && o.layer == g.layer)
            .flat_map(|o| o.ends)
            .chain(vias.iter().filter(|v| v.net == g.net).map(|v| v.at));
        for p in held {
            if inside(g.ends, p) && !moves(p) {
                middle.push((p, false));
            }
        }
        for o in &others {
            for d in o.pads.iter().filter(|d| {
                d.net == g.net
                    && (d.through || o.layer == g.layer)
                    && !g.ends.iter().any(|e| d.holds(*e))
            }) {
                middle.extend(on_track(d, g.ends).map(|p| (p, false)));
            }
        }
        middle.retain(|(p, _)| !g.ends.contains(p));
        let far = |p: Pt| {
            let d = [0, 1].map(|i| i128::from(p[i] - g.ends[0][i]));
            d[0] * d[0] + d[1] * d[1]
        };
        middle.sort_by_key(|(p, _)| far(*p));
        middle.dedup_by_key(|(p, _)| *p);
        let stops: Vec<(Pt, bool)> = std::iter::once((g.ends[0], moves(g.ends[0])))
            .chain(middle)
            .chain([(g.ends[1], moves(g.ends[1]))])
            .collect();
        if stops.iter().all(|(p, m)| !m || shift(*p) == *p) {
            continue;
        }
        let mut pieces: Vec<(bool, [Pt; 2])> = vec![];
        for w in stops.windows(2) {
            let ((a, am), (z, zm)) = (w[0], w[1]);
            if am == zm {
                let ends = if am { [shift(a), shift(z)] } else { [a, z] };
                // Join stretches that stayed in one line.
                match pieces.last_mut() {
                    Some((kept, last)) if *kept != am && last[1] == ends[0] => last[1] = ends[1],
                    _ => pieces.push((!am, ends)),
                }
                continue;
            }
            let path = if am {
                let mut p = follow(z, shift(a), a);
                p.reverse();
                p
            } else {
                follow(a, shift(z), z)
            };
            // Mark as "kept" only what did not move.
            pieces.extend(path.windows(2).map(|p| (false, [p[0], p[1]])));
        }
        pieces.retain(|(_, [a, z])| a != z);
        let main = pieces.iter().position(|p| p.0).unwrap_or(0);
        if pieces.is_empty() {
            out.remove.push(g.id.to_owned());
        }
        for (i, (_, ends)) in pieces.into_iter().enumerate() {
            out.tracks.push(if i == main {
                TrackEdit {
                    id: Some(g.id.to_owned()),
                    points: Some(ends),
                    ..Default::default()
                }
            } else {
                TrackEdit {
                    net: Some(g.net.to_owned()),
                    layer: Some(g.layer.to_owned()),
                    width_nm: Some(g.width),
                    points: Some(ends),
                    ..Default::default()
                }
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    const BOARD: &str = r#"(kicad_pcb (version 20260206)
      (layers (0 "F.Cu" signal)(2 "B.Cu" signal))
      (footprint "R" (layer "F.Cu")(uuid "r1")(at 20 20)
        (pad "1" smd rect(at -1 0)(size 1 1)(layers "F.Cu")(net "A"))
        (pad "2" smd rect(at 1 0)(size 1 1)(layers "F.Cu")(net "B")))
      (footprint "R" (layer "F.Cu")(uuid "r2")(at 40 20)
        (pad "1" smd rect(at 0 0)(size 1 1)(layers "F.Cu")(net "B")))
      (segment(start 21 20)(end 30 20)(width 0.3)(layer "F.Cu")(net "B")(uuid "t1"))
      (segment(start 30 20)(end 40 20)(width 0.3)(layer "F.Cu")(net "B")(uuid "t2"))
      (segment(start 19 20)(end 10 20)(width 0.3)(layer "B.Cu")(net "A")(uuid "t3")))"#;
    fn moved(xy: Pt, turns: u8) -> Result<(CopperEdit, String)> {
        let edit = carry(BOARD, "r1", xy, turns)?;
        let mut n = 0;
        let text = super::super::edit_copper(BOARD, &edit, || {
            n += 1;
            Ok(format!("new{n}"))
        })?;
        let text = super::super::edit_pcb(&text, &[("r1", xy, turns)], &[], &[], || {
            anyhow::bail!("no")
        })?;
        Ok((edit, text))
    }
    #[test]
    fn tracks_follow_on_the_pads_own_side_only() -> Result<()> {
        for (xy, turns) in [([20_000_000, 23_000_000], 0), ([18_000_000, 17_500_000], 1)] {
            let (edit, text) = moved(xy, turns)?;
            assert!(edit.remove.is_empty());
            let b = root(&text)?;
            let part = part(&b, b.all("footprint").next().unwrap())?;
            let pad = &part.pads[1];
            // One chain from the moved pad to the end that stayed.
            let segs: Vec<[Pt; 2]> = b
                .all("segment")
                .filter(|s| s.field("net") == "B" && s.field("uuid") != "t2")
                .map(|s| ["start", "end"].map(|k| pos(s.all(k).next().unwrap()).unwrap()))
                .collect();
            let count = |p: Pt| segs.iter().flatten().filter(|q| **q == p).count();
            assert_eq!(count(pad.at), 1, "{segs:?}");
            assert_eq!(count([30_000_000, 20_000_000]), 1);
            for [a, z] in &segs {
                let d = [0, 1].map(|i| (a[i] - z[i]).abs());
                assert!(d[0] == 0 || d[1] == 0 || d[0] == d[1], "{segs:?}");
                assert!(
                    [a, z].iter().all(|p| **p == pad.at
                        || **p == [30_000_000, 20_000_000]
                        || count(**p) == 2)
                );
            }
            // The far track and the one on the other side are untouched.
            for kept in ["t2", "t3"] {
                let find = |s: &str| {
                    root(s)
                        .unwrap()
                        .kids
                        .iter()
                        .find(|k| k.field("uuid") == kept)
                        .unwrap()
                        .s
                        .to_owned()
                };
                assert_eq!(find(&text), find(BOARD));
            }
        }
        Ok(())
    }
    #[test]
    fn unmoved_parts_change_nothing() -> Result<()> {
        assert!(carry(BOARD, "r1", [20_000_000, 20_000_000], 0)?.is_empty());
        Ok(())
    }
}
