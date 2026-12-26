//! KiCad stores pad and field angles in board space and their positions locally.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Via {
    /// Zero-based vertex after the first where this route switches copper sides.
    /// On the last vertex the route ends in the via, for example at a plane.
    pub point: usize,
    pub size_nm: i64,
    pub drill_nm: i64,
    /// Copper layer the track goes on to. Without it F.Cu and B.Cu alternate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Route {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vias: Vec<Via>,
    pub net: String,
    pub layer: String,
    pub width_nm: i64,
    pub points: Vec<[i64; 2]>,
}

impl Route {
    /// The layers this track uses, starting with its own and one more per via.
    pub fn layers(&self) -> Vec<&str> {
        let mut out = vec![self.layer.as_str()];
        for via in &self.vias {
            let from = out[out.len() - 1];
            out.push(match &via.to {
                Some(to) => to,
                None if from == "F.Cu" => "B.Cu",
                None => "F.Cu",
            });
        }
        out
    }
    // Called after edit_pcb has checked point coordinates and via indices.
    pub fn feedback(&self, route: usize) -> Vec<Value> {
        let mut warnings = Vec::new();
        for (i, pair) in self.points.windows(2).enumerate() {
            let [x, y] = [0, 1].map(|k| pair[1][k] - pair[0][k]);
            if x != 0 && y != 0 && x.abs() != y.abs() {
                warnings.push(json!({"route":route,"net":self.net,"point":i,"xy_nm":pair[0],"kind":"off_45_segment"}));
            }
            if i == 0 || self.vias.iter().any(|v| v.point == i) {
                continue;
            }
            let [u, v] = [0, 1].map(|k| pair[0][k] - self.points[i - 1][k]);
            let dot = i128::from(x) * i128::from(u) + i128::from(y) * i128::from(v);
            if dot <= 0 {
                let mut warning = json!({"route":route,"net":self.net,"point":i,"xy_nm":pair[0],"kind":"sharp_bend"});
                // Suggest a cutback for perpendicular grid segments. Keep agent
                // coordinates untouched: the new diagonal still needs fresh DRC.
                let grid = |a: i64, b: i64| a == 0 || b == 0 || a.abs() == b.abs();
                let trim = (2 * self.width_nm)
                    .min(u.abs().max(v.abs()) / 3)
                    .min(x.abs().max(y.abs()) / 3);
                if dot == 0 && grid(x, y) && grid(u, v) && trim > 0 {
                    let [cx, cy] = pair[0];
                    warning["suggested_replacement_nm"] = json!([
                        [cx - trim * u.signum(), cy - trim * v.signum()],
                        [cx + trim * x.signum(), cy + trim * y.signum()]
                    ]);
                }
                warnings.push(warning);
            }
        }
        warnings
    }
}

pub(super) fn point(a: [i64; 2]) -> Result<String> {
    ensure!(
        a.iter().all(|v| v.unsigned_abs() < 2_100_000_000),
        "coordinate out of range"
    );
    Ok(format!("{:.6} {:.6}", a[0] as f64 / 1e6, a[1] as f64 / 1e6))
}
pub(super) type Patches = Vec<(Range<usize>, String)>;
pub(super) fn apply(s: &str, mut patches: Patches) -> Result<String> {
    patches.sort_by_key(|p| p.0.start);
    let mut out = s.to_owned();
    let mut end = s.len();
    for (r, text) in patches.into_iter().rev() {
        ensure!(r.end <= end, "overlapping edits");
        end = r.start;
        out.replace_range(r, &text);
    }
    Ok(out)
}
pub(super) fn angle(at: &Node, turns: u8, patches: &mut Patches) -> Result<()> {
    let old = at.kids.get(3);
    let a = old
        .map(|n| n.s.parse::<f64>())
        .transpose()?
        .unwrap_or_default();
    ensure!(a.is_finite() && a.abs() <= 360., "unsupported angle");
    let next = (a + 90. * f64::from(turns) + 180.).rem_euclid(360.) - 180.;
    patches.push((
        at.kids[2].r.end..old.unwrap_or(&at.kids[2]).r.end,
        format!(" {next:.6}"),
    ));
    Ok(())
}
pub fn edit_pcb(
    s: &str,
    poses: &[(&str, [i64; 2], u8)],
    routes: &[Route],
    zones: &[super::Zone],
    mut uuid: impl FnMut() -> Result<String>,
) -> Result<String> {
    let n = root(s)?;
    editable(&n)?;
    let mut patches = vec![];
    for &(id, xy, turns) in poses {
        let mut found = n.all("footprint").filter(|f| f.field("uuid") == id);
        let f = found.next().context("unknown footprint")?;
        ensure!(
            !id.is_empty() && found.next().is_none() && f.all("uuid").count() == 1,
            "ambiguous ID"
        );
        ensure!(
            !locked(f)
                && !has_outline(f)
                && matches!(f.field("layer"), "F.Cu" | "B.Cu")
                && f.all("at").count() == 1,
            "locked or unsupported footprint"
        );
        ensure!(!n.all("group").any(|g| g.s.contains(id)), "grouped item");
        let at = f.all("at").next().unwrap();
        let old = pos(at)?;
        ensure!(
            turns < 4 && (old != xy || turns != 0),
            "unchanged or invalid rotation"
        );
        point(xy)?;
        for i in 0..2 {
            if old[i] != xy[i] {
                patches.push((
                    at.kids[i + 1].r.clone(),
                    format!("{:.6}", xy[i] as f64 / 1e6),
                ));
            }
        }
        // Keepouts and dimensions of a footprint are stored in board coordinates.
        let place = |p: [i64; 2]| -> [i64; 2] {
            let [x, y] = [p[0] - old[0], p[1] - old[1]];
            let [x, y] = match turns {
                0 => [x, y],
                1 => [y, -x],
                2 => [-x, -y],
                _ => [-y, x],
            };
            [xy[0] + x, xy[1] + y]
        };
        for item in f
            .kids
            .iter()
            .filter(|x| matches!(x.tag(), "zone" | "dimension"))
        {
            for p in item
                .all("polygon")
                .chain(item.all("filled_polygon"))
                .chain([item])
                .flat_map(|n| n.all("pts"))
                .flat_map(|n| &n.kids[1..])
            {
                ensure!(p.tag() == "xy", "curved keepout in a moved footprint");
                patches.push((p.kids[1].r.start..p.kids[2].r.end, point(place(pos(p)?))?));
            }
            for text in item.all("gr_text") {
                let at = text.all("at").next().context("dimension text")?;
                let [x, y] = place(pos(at)?);
                patches.push((at.kids[1].r.start..at.kids[2].r.end, point([x, y])?));
                if turns != 0 {
                    angle(at, turns, &mut patches)?;
                }
            }
            if turns % 2 == 1
                && let Some(o) = item.all("orientation").next()
            {
                let next = if o.arg(1) == "0" { "1" } else { "0" };
                patches.push((o.kids[1].r.clone(), next.into()));
            }
        }
        if turns != 0 {
            angle(at, turns, &mut patches)?;
            for item in f
                .kids
                .iter()
                .filter(|x| matches!(x.tag(), "pad" | "property" | "fp_text"))
            {
                // Some properties are plain data without a place.
                let Some(at) = item.all("at").next() else {
                    ensure!(item.tag() != "pad", "missing pad position");
                    continue;
                };
                pos(at)?;
                angle(at, turns, &mut patches)?;
            }
        }
    }
    let mut extra = String::new();
    let has_layer = |name: &str| {
        n.all("layers")
            .any(|l| l.kids.iter().any(|a| a.arg(1) == name))
    };
    let copper_layers: Vec<_> = n
        .all("layers")
        .flat_map(|l| &l.kids)
        .map(|a| a.arg(1))
        .filter(|l| l.ends_with(".Cu"))
        .collect();
    let mut via_sites = std::collections::BTreeSet::new();
    for r in routes {
        ensure!(
            (2..=256).contains(&r.points.len()) && (10_000..=10_000_000).contains(&r.width_nm),
            "invalid trace size"
        );
        ensure!(
            super::router::LAYERS.contains(&r.layer.as_str()) && has_layer(&r.layer),
            "unsupported trace layer {}. This board has {}",
            r.layer,
            copper_layers.join(", ")
        );
        let code = n.net_token(&r.net, "trace")?;
        let mut last = 0;
        for via in &r.vias {
            ensure!(
                via.point > last && via.point < r.points.len(),
                "vias must use increasing, unique point indices after the first point"
            );
            ensure!(
                (10_000..via.size_nm).contains(&via.drill_nm) && via.size_nm <= 10_000_000,
                "invalid via size or drill"
            );
            ensure!(
                via_sites.insert(r.points[via.point]),
                "duplicate via location"
            );
            last = via.point;
        }
        let mut vias = r.vias.iter().peekable();
        let on = r.layers();
        let mut leg = 0;
        for pair in on.windows(2) {
            ensure!(pair[0] != pair[1], "a via must change the copper layer");
            ensure!(
                super::router::LAYERS.contains(&pair[1]) && has_layer(pair[1]),
                "missing destination copper layer {}",
                pair[1]
            );
        }
        for (i, pair) in r.points.windows(2).enumerate() {
            ensure!(pair[0] != pair[1], "zero length trace");
            extra.push_str(&format!("\n (segment (start {}) (end {}) (width {:.6}) (layer \"{}\") (net {}) (uuid \"{}\"))",point(pair[0])?,point(pair[1])?,r.width_nm as f64/1e6,on[leg],code,uuid()?));
            if let Some(via) = vias.next_if(|v| v.point == i + 1) {
                leg += 1;
                extra.push_str(&format!(
                    r#"
 (via (at {}) (size {:.6}) (drill {:.6}) (layers "F.Cu" "B.Cu") (net {}) (uuid "{}"))"#,
                    point(pair[1])?,
                    via.size_nm as f64 / 1e6,
                    via.drill_nm as f64 / 1e6,
                    code,
                    uuid()?
                ));
            }
        }
    }
    ensure!(zones.len() <= 32, "too many zones");
    for z in zones {
        z.check()?;
        ensure!(
            super::router::LAYERS.contains(&z.layer.as_str()) && has_layer(&z.layer),
            "unsupported zone layer"
        );
        let code = n.net_token(&z.net, "zone")?;
        extra.push_str(&z.write(&code, &uuid()?)?);
    }
    super::zone::conflicts(zones)?;
    let end = n.r.end - 1;
    patches.push((end..end, extra));
    apply(s, patches)
}
