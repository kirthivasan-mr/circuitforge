//! Route a board again that already has tracks. Saved copper is fixed for the
//! router, so a pin can be shut in by tracks of an earlier run. When
//! connections stay open, the ordinary tracks of the nets near them are taken
//! up and routed again, then those of all nets. A result only counts when
//! fewer connections stay open than without that. Tracks wider than their
//! class, arcs, locked and grouped copper and single vias stay where they are.
use super::*;

/// How far from an open connection saved tracks are taken up first.
const NEAR: i64 = 3_000_000;

struct Loose<'a> {
    node: &'a Node<'a>,
    net: String,
    pts: Vec<Pt>,
}

/// Saved copper that may be taken up.
fn loose<'a>(b: &'a Node<'a>, d: &Design) -> Result<Vec<Loose<'a>>> {
    let grouped: BTreeSet<&str> = b
        .all("group")
        .filter_map(|g| g.all("members").next())
        .flat_map(|m| (1..m.kids.len().max(1) + 1).map(|i| m.arg(i)))
        .filter(|id| !id.is_empty())
        .collect();
    let mut free = vec![];
    let mut firm: Vec<(String, Vec<Pt>, i64)> = vec![];
    let mut holes = vec![];
    for n in &b.kids {
        if !matches!(n.tag(), "segment" | "arc" | "via") {
            continue;
        }
        let code = n.field("net");
        let net = if b.named_nets() {
            code.to_owned()
        } else {
            b.all("net")
                .find(|x| x.arg(1) == code)
                .map_or(String::new(), |x| x.arg(2).to_owned())
        };
        let at = |key: &str| -> Result<Pt> {
            pos(n.all(key).next().context("missing copper coordinate")?)
        };
        let held = n.field("locked") == "yes"
            || n.kids
                .iter()
                .any(|k| k.kids.is_empty() && k.tag() == "locked")
            || grouped.contains(n.field("uuid"))
            || !d.pads.iter().any(|p| p.net == net);
        if n.tag() == "via" {
            if !held {
                let pts = vec![at("at")?];
                holes.push(Loose { node: n, net, pts });
            }
            continue;
        }
        let width = nm(n.field("width"))?;
        let mut pts = vec![at("start")?, at("end")?];
        if n.tag() == "segment" && !held && width <= class(d, &net).width {
            free.push(Loose { node: n, net, pts });
        } else {
            if n.tag() == "arc" {
                pts.insert(1, at("mid")?);
            }
            firm.push((net, pts, width / 2));
        }
    }
    // A via goes with its tracks, unless other copper needs it.
    for v in holes {
        let on = |pts: &[Pt], more: i64| {
            pts.windows(2)
                .any(|w| seg(v.pts[0], w[0], w[1]) <= more as f64)
        };
        let half = nm(v.node.field("size"))? / 2;
        let needed = firm.iter().any(|(n, p, w)| *n == v.net && on(p, w + half));
        if !needed && free.iter().any(|t| t.net == v.net && on(&t.pts, half)) {
            free.push(v)
        }
    }
    Ok(free)
}

/// Like `constrained`, on a board that may have tracks. Returns the board the
/// new copper belongs to, without the tracks that were taken up.
pub fn reroute(
    board: &str,
    settings: &Value,
    width_nm: Option<i64>,
    passes: u32,
    timeout: Duration,
    rules: &Constraints,
) -> Result<(String, Copper, Value)> {
    let begin = Instant::now();
    let go = |board: &str, time: Duration| solve(board, settings, width_nm, passes, time, rules);
    let d = specctra::geometry::<false>(board, settings, width_nm)
        .context("unsupported_for_autoroute")?;
    let b = root(board)?;
    let free = loose(&b, &d)?;
    let (copper, report) = go(
        board,
        if free.is_empty() {
            timeout
        } else {
            timeout / 4
        },
    )?;
    let open = |r: &Value| r["missed"].as_array().map_or(0, Vec::len);
    let before = open(&report);
    let mut best = (board.to_owned(), copper, report);
    if before == 0 || free.is_empty() {
        some(&best.1)?;
        return Ok(best);
    }
    let point = |v: &Value| -> Option<Pt> { Some([v[0].as_i64()?, v[1].as_i64()?]) };
    let areas: Vec<[Pt; 2]> = best.2["missed"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let a = point(&m["from"])?;
            let b = point(&m["to"]).unwrap_or(a);
            Some([
                [0, 1].map(|k| a[k].min(b[k]) - NEAR),
                [0, 1].map(|k| a[k].max(b[k]) + NEAR),
            ])
        })
        .collect();
    let near: BTreeSet<&str> = free
        .iter()
        .filter(|t| {
            let lo = [0, 1].map(|k| t.pts.iter().map(|p| p[k]).min().unwrap());
            let hi = [0, 1].map(|k| t.pts.iter().map(|p| p[k]).max().unwrap());
            areas
                .iter()
                .any(|[a, b]| (0..2).all(|k| lo[k] <= b[k] && hi[k] >= a[k]))
        })
        .map(|t| t.net.as_str())
        .collect();
    let all: BTreeSet<&str> = free.iter().map(|t| t.net.as_str()).collect();
    // Two rounds only pay when the first one is much smaller.
    let rounds = if 2 * near.len() > all.len() {
        vec![all]
    } else {
        vec![near, all]
    };
    let count = rounds.len() as u32;
    for (i, nets) in rounds.into_iter().enumerate() {
        let left = timeout.saturating_sub(begin.elapsed());
        if nets.is_empty() || left < Duration::from_secs(2) || watch::stopped() {
            continue;
        }
        watch::again();
        let gone: Vec<&Loose> = free.iter().filter(|t| nets.contains(&*t.net)).collect();
        let patches = gone.iter().map(|t| (t.node.r.clone(), String::new()));
        let cleared = crate::board::edit::apply(board, patches.collect())?;
        let Ok((copper, mut report)) = go(&cleared, left / (count - i as u32)) else {
            continue;
        };
        if open(&report) < open(&best.2) {
            let vias = gone.iter().filter(|t| t.node.tag() == "via").count();
            report["taken_up"] =
                json!({"open_before":before,"tracks":gone.len()-vias,"vias":vias,"nets":nets});
            best = (cleared, copper, report);
        }
        if open(&best.2) == 0 {
            break;
        }
    }
    some(&best.1)?;
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// "Signal" has to cross the detour that "Wall" takes on the only layer.
    fn shut(track: &str, zone: &str) -> String {
        let line = |a: &str, b: &str| {
            format!(r#"(segment (start {a})(end {b})(width 0.2)(layer "F.Cu")(net 2){track})"#)
        };
        let walls: String = ["7 1", "10 1", "10 7.2", "5 7.2", "5 3", "7 3"]
            .windows(2)
            .map(|w| line(w[0], w[1]))
            .collect();
        format!(
            r#"(kicad_pcb (version 20241229)(layers (0 "F.Cu" signal)(2 "B.Cu" signal))
            (gr_rect(start 0 0)(end 14 8)(layer "Edge.Cuts"))(net 1 "Signal")(net 2 "Wall")
            (footprint "A"(layer "F.Cu")(at 0 0)
            (pad "1" smd rect(at 2 4)(size 1 1)(layers "F.Cu")(net 1 "Signal"))
            (pad "2" smd rect(at 12 4)(size 1 1)(layers "F.Cu")(net 1 "Signal"))
            (pad "3" smd rect(at 7 1)(size 1 1)(layers "F.Cu")(net 2 "Wall"))
            (pad "4" smd rect(at 7 3)(size 1 1)(layers "F.Cu")(net 2 "Wall")))
            {walls}{zone}
            (zone (layers "B.Cu")(keepout(tracks not_allowed)(vias not_allowed))(polygon(pts(xy 0 0)(xy 14 0)(xy 14 8)(xy 0 8)))))"#
        )
    }
    fn run(board: &str) -> Result<(String, Copper, Value)> {
        let time = Duration::from_secs(8);
        reroute(board, &Value::Null, None, 3, time, &Constraints::default())
    }
    #[test]
    fn saved_tracks_make_room_for_a_shut_in_pin() {
        let (board, copper, report) = run(&shut("", "")).unwrap();
        assert_eq!(report["missed"], json!([]), "{report}");
        assert_eq!(report["taken_up"]["open_before"], 1);
        assert_eq!(report["taken_up"]["tracks"], 5);
        assert!(!board.contains("(segment"));
        let nets: BTreeSet<&str> = copper.routes.iter().map(|r| r.net.as_str()).collect();
        assert_eq!(nets, BTreeSet::from(["Signal", "Wall"]));
    }
    #[test]
    fn locked_and_wide_tracks_stay() {
        for board in [
            shut("(locked yes)", ""),
            shut("", "").replace("(width 0.2)", "(width 0.4)"),
        ] {
            let error = run(&board).err().unwrap().to_string();
            assert_eq!(error, "no routes found");
        }
    }
    #[test]
    fn routes_next_to_saved_pours_of_old_and_new_boards() {
        let pour = |net: &str| {
            format!(r#"(zone {net}(layer "F.Cu")(polygon(pts(xy 1 1)(xy 13 1)(xy 13 7)(xy 1 7))))"#)
        };
        let old = shut("", &pour(r#"(net 2)(net_name "Wall")"#));
        assert_eq!(run(&old).unwrap().2["missed"], json!([]));
        // KiCad 10 names the net itself and has no net_name.
        let new = shut("", &pour(r#"(net "Wall")"#))
            .replace("20241229", "20260206")
            .replace(r#"(net 1 "Signal")(net 2 "Wall")"#, "")
            .replace(r#"(net 1 "Signal")"#, r#"(net "Signal")"#)
            .replace(r#"(net 2 "Wall")"#, r#"(net "Wall")"#)
            .replace("(net 2)", r#"(net "Wall")"#);
        assert_eq!(run(&new).unwrap().2["missed"], json!([]));
    }
}
