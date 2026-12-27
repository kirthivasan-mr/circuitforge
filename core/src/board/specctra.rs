//! Restricted two-layer Specctra interchange. Only opaque identifiers leave the board.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

pub(super) struct Land {
    pub terminal: String,
    pub center: [i64; 2],
    pub lo: [i64; 2],
    pub hi: [i64; 2],
    pub radius: i64,
    pub mask: u8,
    pub net: String,
    pub plated: bool,
    /// Exact outline of a pad that is not at a quarter turn. `lo` and `hi`
    /// are its outer bounds.
    pub tilt: Option<Tilt>,
}
pub(super) struct Tilt {
    pub angle: f64,
    pub mid: [i64; 2],
    pub half: [i64; 2],
}
pub(super) struct Keepout {
    pub mask: u8,
    pub pts: Vec<[i64; 2]>,
}
fn mask(ls: &[&str]) -> u8 {
    super::router::LAYERS
        .iter()
        .enumerate()
        .fold(0, |m, (i, l)| m | (u8::from(ls.contains(l)) << i))
}
/// Resolved routing dimensions of one KiCad net class.
#[derive(Clone, Debug)]
pub(super) struct Class {
    pub name: String,
    pub width: i64,
    pub clearance: i64,
    pub via: i64,
    pub drill: i64,
}
/// A named-net copper pour. KiCad refills it after routing, so it is not an
/// obstacle; it marks an existing plane for the planner.
pub(super) struct Pour {
    pub net: String,
    pub layer: String,
}
pub struct Design {
    pub(super) layer_count: usize,
    /// Closed Edge.Cuts loops in nm. The first is the outer boundary, the rest are cutouts.
    pub(super) outline: Vec<Vec<[i64; 2]>>,
    pub(super) classes: Vec<Class>,
    pub(super) class_of: BTreeMap<String, usize>,
    pub(super) pours: Vec<Pour>,
    pub(super) pads: Vec<Land>,
    pub(super) keepouts: Vec<Keepout>,
    pub(super) clearance: i64,
    /// Narrowest track the board rules allow.
    pub(super) least: i64,
    pub(super) edge: i64,
    pub dsn: String,
    pub access_windows: usize,
    pub(super) width: i64,
    nets: BTreeMap<String, String>,
    pub(super) via: i64,
    pub(super) drill: i64,
    pub(super) low: [i64; 2],
    pub(super) high: [i64; 2],
}
pub struct Copper {
    pub widened: usize,
    /// Per-net via diameter and drill where a net class differs from the default.
    pub via_sizes: BTreeMap<String, [i64; 2]>,
    /// Plane zones planned by the router, applied after routing and refilled by KiCad.
    pub zones: Vec<super::Zone>,
    pub(super) via: i64,
    pub(super) drill: i64,
    pub routes: Vec<Route>,
    pub vias: Vec<(String, [i64; 2])>,
}

fn child<'n, 's>(n: &'n Node<'s>, k: &str) -> Result<&'n Node<'s>> {
    n.kids
        .iter()
        .find(|v| v.tag() == k)
        .with_context(|| format!("missing {k}"))
}
fn um(n: i64) -> String {
    format!("{:.3}", n as f64 / 1000.)
}
fn xy([x, y]: [i64; 2]) -> String {
    format!("{} {}", um(x), um(-y))
}
fn layers(n: &Node, count: usize) -> Result<Vec<&'static str>> {
    let names: Vec<_> = n
        .all("layers")
        .flat_map(|v| v.kids.iter().skip(1))
        .map(|v| v.s.trim_matches('"'))
        .chain(n.all("layer").map(|v| v.arg(1)))
        .collect();
    Ok(super::router::LAYERS[..count]
        .iter()
        .copied()
        .filter(|v| names.contains(v) || names.contains(&"*.Cu"))
        .collect())
}
fn keepout<const EXPORT: bool>(
    out: &mut String,
    keepouts: &mut Vec<Keepout>,
    z: &Node,
    count: usize,
) -> Result<()> {
    child(z, "keepout")?;
    let pts = child(child(z, "polygon")?, "pts")?;
    ensure!(
        z.all("polygon").count() == 1 && pts.all("xy").count() >= 3,
        "invalid keepout"
    );
    let ls = layers(z, count)?;
    ensure!(!ls.is_empty(), "unknown keepout layer");
    keepouts.push(Keepout {
        mask: mask(&ls),
        pts: pts.all("xy").map(pos).collect::<Result<_>>()?,
    });
    if EXPORT {
        for l in ls {
            write!(out, "(keepout \"\" (polygon {l} 0")?;
            for pt in pts.all("xy").chain(pts.all("xy").take(1)) {
                write!(out, " {}", xy(pos(pt)?))?;
            }
            out.push_str("))\n");
        }
    }
    Ok(())
}
pub fn design(src: &str, settings: &Value, width_nm: Option<i64>) -> Result<Design> {
    geometry::<true>(src, settings, width_nm)
}
/// The native engine shares physical geometry with the interchange tool but
/// bypasses all Specctra serialization, alias generation and session parsing.
pub(super) fn geometry<const EXPORT: bool>(
    src: &str,
    settings: &Value,
    width_nm: Option<i64>,
) -> Result<Design> {
    let b = root(src)?;
    let stack: Vec<_> = child(&b, "layers")?
        .kids
        .iter()
        .map(|n| n.arg(1))
        .filter(|l| l.ends_with(".Cu"))
        .collect();
    let count = stack.len();
    ensure!(
        b.tag() == "kicad_pcb"
            && matches!(count, 2 | 4 | 6 | 8)
            && (!EXPORT || count == 2)
            && super::router::LAYERS[..count]
                .iter()
                .all(|l| stack.contains(l)),
        "unsupported copper stack"
    );
    // The native engine reserves existing copper itself (router/existing.rs).
    ensure!(
        !b.kids.iter().any(|g| match g.tag() {
            "via" | "segment" | "arc" => EXPORT,
            "footprint" | "zone" => false,
            _ => EXPORT && g.field("layer").ends_with(".Cu"),
        }),
        "unsupported copper drawing, arc or pre-routed interchange board"
    );
    let outline = super::outline::loops(&b)?;
    ensure!(
        !EXPORT || (outline.len() == 1 && outline[0].len() == 4),
        "one rectangular outline required"
    );
    let low = [0, 1].map(|k| outline[0].iter().map(|p| p[k]).min().unwrap());
    let high = [0, 1].map(|k| outline[0].iter().map(|p| p[k]).max().unwrap());
    ensure!(low[0] < high[0] && low[1] < high[1], "unsupported outline");
    let rules = &settings["board"]["design_settings"]["rules"];
    let val = |v: &Value, d: i64| -> Result<i64> {
        if v.is_null() {
            Ok(d)
        } else {
            nm(&v.to_string())
        }
    };
    let names: Vec<_> = b
        .net_names()
        .into_iter()
        .filter(|n| !n.is_empty())
        .collect();
    let (classes, class_of) = super::router::classes::resolve(settings, width_nm, &names)?;
    ensure!(!EXPORT || classes.len() == 1, "multiple net classes");
    let used = || std::iter::once(&classes[0]).chain(class_of.values().map(|&i| &classes[i]));
    let width = used().map(|c| c.width).min().unwrap();
    let clearance = used().map(|c| c.clearance).min().unwrap();
    let via = used().map(|c| c.via).min().unwrap();
    let drill = classes[0].drill;
    let mut structure = if EXPORT {
        format!(
            "(pcb board.dsn (parser (string_quote \") (space_in_quoted_tokens on) (host_cad \"KiCad's Pcbnew\")) (resolution um 1000) (unit um)\n(structure (layer F.Cu (type signal)(property (index 0))) (layer B.Cu (type signal)(property (index 1))) (boundary (rect pcb {} {})) (via V) (rule (width {}) (clearance {}) (clearance {} (type smd_smd)))\n",
            xy([low[0], high[1]]),
            xy([high[0], low[1]]),
            um(width),
            um(clearance),
            um(clearance / 4)
        )
    } else {
        String::new()
    };
    let mut pads = Vec::new();
    let mut keepouts = Vec::new();
    let edge = val(&rules["min_copper_edge_clearance"], 500000)?;
    let mut access_windows = 0;
    let mut placement = String::new();
    let mut images = String::new();
    let mut stacks = String::new();
    let mut pins = BTreeMap::<String, Vec<String>>::new();
    let mut nets = BTreeMap::new();
    let mut pours = Vec::new();
    for z in b.all("zone") {
        if !EXPORT && z.all("keepout").next().is_none() {
            // KiCad 10 names the net of a pour in `net`, older releases in `net_name`.
            let net = match z.field("net_name") {
                "" if b.named_nets() => z.field("net"),
                name => name,
            };
            ensure!(!net.is_empty(), "copper pour without a net");
            for layer in layers(z, count)? {
                pours.push(Pour {
                    net: net.to_owned(),
                    layer: layer.to_owned(),
                });
            }
            continue;
        }
        keepout::<EXPORT>(&mut structure, &mut keepouts, z, count)?;
    }
    for (i, f) in b.all("footprint").enumerate() {
        // Saved coordinates of a part on the back are already mirrored.
        ensure!(
            matches!(f.field("layer"), "F.Cu" | "B.Cu")
                && (!EXPORT || f.field("layer") == "F.Cu" && !has_outline(f)),
            "unsupported footprint"
        );
        let name = f
            .all("property")
            .find(|v| v.arg(1) == "Reference")
            .map_or("", |v| v.arg(2));
        for z in f.all("zone") {
            keepout::<EXPORT>(&mut structure, &mut keepouts, z, count)?;
        }
        let at = child(f, "at")?;
        let origin = pos(at)?;
        if EXPORT {
            writeln!(
                placement,
                "(component I{i} (place P{i} {} front 0))",
                xy(origin)
            )?;
            write!(images, "(image I{i}")?;
        }
        for (j, p) in f.all("pad").enumerate() {
            let ls = layers(p, count)?;
            if ls.is_empty() && matches!(p.arg(2), "smd" | "connect") {
                continue;
            }
            ensure!(
                !ls.is_empty()
                    && matches!(p.arg(2), "smd" | "connect" | "thru_hole" | "np_thru_hole"),
                "unsupported pad type {} on {name}.{}",
                p.arg(2),
                p.arg(1)
            );
            let pa = child(p, "at")?;
            let (turn, angle) = (degrees(at)?, degrees(pa)?);
            ensure!(
                !EXPORT || turn % 90. == 0. && angle % 90. == 0.,
                "unsupported rotation"
            );
            let square = angle % 90. == 0.;
            let mut center = turned(pos(pa)?, turn);
            let [w, h] = pos(child(p, "size")?)?;
            ensure!(
                w > 0
                    && h > 0
                    && matches!(
                        p.arg(3),
                        "circle" | "rect" | "roundrect" | "oval" | "custom"
                    ),
                "unsupported pad shape {} on {name}.{}",
                p.arg(3),
                p.arg(1)
            );
            let mut a = [-((w + 1) / 2), -((h + 1) / 2)];
            let mut c = [-a[0], -a[1]];
            // Conservative bounds include the anchor and all filled polygon primitives.
            if p.arg(3) == "custom" {
                for g in child(p, "primitives")?.kids.iter().skip(1) {
                    let line = match g.field("width") {
                        "" => 0,
                        text => nm(text)?,
                    };
                    let mut r = (line + 1) / 2;
                    let points = match g.tag() {
                        "gr_poly" => child(g, "pts")?
                            .all("xy")
                            .map(pos)
                            .collect::<Result<Vec<_>>>()?,
                        "gr_line" | "gr_rect" => {
                            vec![pos(child(g, "start")?)?, pos(child(g, "end")?)?]
                        }
                        "gr_arc" => {
                            let [s, m, e] =
                                ["start", "mid", "end"].map(|k| child(g, k).and_then(pos));
                            let s = s?;
                            let mut all = super::outline::arc(s, m?, e?)?;
                            all.push(s);
                            r += super::outline::CHORD;
                            all
                        }
                        "gr_circle" => {
                            let (m, e) = (pos(child(g, "center")?)?, pos(child(g, "end")?)?);
                            r += ((e[0] - m[0]) as f64).hypot((e[1] - m[1]) as f64).ceil() as i64;
                            vec![m]
                        }
                        other => {
                            anyhow::bail!("unsupported pad drawing {other} on {name}.{}", p.arg(1))
                        }
                    };
                    ensure!(
                        !EXPORT || g.tag() == "gr_poly" && line == 0,
                        "unsupported pad primitive"
                    );
                    for q in points {
                        for k in 0..2 {
                            a[k] = a[k].min(q[k] - r);
                            c[k] = c[k].max(q[k] + r);
                        }
                    }
                }
            }
            let mut from = turned(a, angle);
            let mut to = turned(c, angle);
            let absolute = [origin[0] + center[0], origin[1] + center[1]];
            let corners = [a, [c[0], a[1]], c, [a[0], c[1]]].map(|q| turned(q, angle));
            let min = [0, 1].map(|k| absolute[k] + corners.iter().map(|q| q[k]).min().unwrap());
            let max = [0, 1].map(|k| absolute[k] + corners.iter().map(|q| q[k]).max().unwrap());
            let tilt = (!square).then(|| {
                let mid = turned([0, 1].map(|k| (a[k] + c[k]) / 2), angle);
                Tilt {
                    angle,
                    mid: [0, 1].map(|k| absolute[k] + mid[k]),
                    half: [0, 1].map(|k| (c[k] - a[k] + 1) / 2),
                }
            });
            let radius = match p.arg(3) {
                "circle" | "oval" => w.min(h) / 2,
                "roundrect" => ((w.min(h) as f64)
                    * p.field("roundrect_rratio")
                        .parse::<f64>()
                        .unwrap_or(0.)
                        .clamp(0., 0.5))
                .floor() as i64,
                _ => 0,
            };
            // A rectangular land in a footprint keepout notch can have an unreachable
            // centre. Target the outer half of its exposed tip, still inside the pad.
            // The real pad and full keepout stay intact for KiCad validation.
            if p.arg(3) == "rect" && square && ls.len() == 1 && f.all("zone").count() == 1 {
                let z = child(f, "zone")?;
                if layers(z, count)?.contains(&ls[0]) {
                    let pts = child(child(z, "polygon")?, "pts")?
                        .all("xy")
                        .map(pos)
                        .collect::<Result<Vec<_>>>()?;
                    let abs = [origin[0] + center[0], origin[1] + center[1]];
                    let bounds = [0, 1].map(|k| {
                        (
                            pts.iter().map(|pt| pt[k]).min().unwrap(),
                            pts.iter().map(|pt| pt[k]).max().unwrap(),
                        )
                    });
                    if (0..2).all(|k| (bounds[k].0..=bounds[k].1).contains(&abs[k])) {
                        for k in 0..2 {
                            let half = from[k].abs();
                            let high = bounds[k].1 - abs[k];
                            let low = abs[k] - bounds[k].0;
                            let tip = (half - high.min(low)) / 4;
                            if tip >= 25000 && high != low {
                                center[k] += if high < low { half - tip } else { tip - half };
                                from[k] = -tip;
                                to[k] = tip;
                                access_windows += 1;
                                break;
                            }
                        }
                    }
                }
            }
            pads.push(Land {
                terminal: format!("{name}.{}", p.arg(1)),
                center: [origin[0] + center[0], origin[1] + center[1]],
                lo: min,
                hi: max,
                radius,
                mask: mask(&ls),
                net: String::new(),
                plated: p.arg(2) == "thru_hole",
                tilt,
            });
            if EXPORT {
                let [x, y] = from;
                let [u, v] = to;
                write!(stacks, "(padstack S{i}_{j}")?;
                for l in ls {
                    if p.arg(3) == "circle" {
                        write!(stacks, " (shape (circle {l} {}))", um(w))?;
                    } else {
                        write!(
                            stacks,
                            " (shape (rect {l} {} {}))",
                            xy([x.min(u), y.max(v)]),
                            xy([x.max(u), y.min(v)])
                        )?;
                    }
                }
                stacks.push_str(" (attach off))\n");
                write!(images, " (pin S{i}_{j} {j} {})", xy(center))?;
            }
            if let Some(n) = p.all("net").next() {
                let (id, name) = if b.named_nets() {
                    let name = n.arg(1);
                    if name.is_empty() {
                        continue;
                    }
                    let index = names
                        .binary_search(&name)
                        .map_err(|_| anyhow::anyhow!("undefined pad net"))?;
                    (u32::try_from(index + 1)?, name)
                } else {
                    let id = n.arg(1).parse::<u32>()?;
                    if id == 0 {
                        continue;
                    }
                    let name = b
                        .all("net")
                        .find(|v| v.arg(1) == n.arg(1))
                        .context("undefined net")?
                        .arg(2);
                    ensure!(!name.is_empty() && n.arg(2) == name, "pad net mismatch");
                    (id, name)
                };
                pads.last_mut().unwrap().net = name.to_owned();
                if EXPORT {
                    let alias = format!("N{id}");
                    nets.insert(alias.clone(), name.to_owned());
                    pins.entry(alias).or_default().push(format!("P{i}-{j}"));
                }
            }
        }
        if EXPORT {
            images.push_str(")\n");
        }
    }
    let dsn = if EXPORT {
        ensure!(
            pins.values().any(|v| v.len() > 1),
            "no routable connections"
        );
        let mut dsn = format!(
            "{structure})\n(placement {placement})\n(library {images}{stacks}(padstack V (shape (circle F.Cu {}))(shape (circle B.Cu {}))(attach off)))\n(network\n",
            um(via),
            um(via)
        );
        for (alias, p) in pins {
            writeln!(dsn, "(net {alias} (pins {}))", p.join(" "))?;
        }
        writeln!(
            dsn,
            "(class kicad_default {} (circuit (use_via V))(rule (width {})(clearance {})))) (wiring))",
            nets.keys().cloned().collect::<Vec<_>>().join(" "),
            um(width),
            um(clearance)
        )?;
        dsn
    } else {
        String::new()
    };
    Ok(Design {
        layer_count: count,
        outline,
        classes,
        class_of,
        pours,
        pads,
        keepouts,
        least: val(&rules["min_track_width"], 150_000)?.max(100_000),
        clearance,
        edge,
        dsn,
        width,
        access_windows,
        nets,
        via,
        drill,
        low,
        high,
    })
}

impl Design {
    pub fn read(&self, s: &str) -> Result<Copper> {
        ensure!(
            s.len() <= 8 * 1024 * 1024 && s.bytes().filter(|c| *c == b'(').count() < 50000,
            "oversized session"
        );
        let session = root(s)?;
        ensure!(
            session.tag() == "session" && session.all("routes").count() == 1,
            "expected one SES routes section"
        );
        let routes = child(&session, "routes")?;
        let res = child(routes, "resolution")?;
        ensure!(
            res.arg(1) == "um" && res.arg(2) == "1000",
            "unexpected SES resolution"
        );
        let point = |v: &Node, i| -> Result<[i64; 2]> {
            let q = [
                v.arg(i).parse::<i64>()?,
                v.arg(i + 1)
                    .parse::<i64>()?
                    .checked_neg()
                    .context("invalid y")?,
            ];
            ensure!(
                (0..2).all(|k| (self.low[k]..=self.high[k]).contains(&q[k])),
                "outside board"
            );
            Ok(q)
        };
        let mut out = Copper {
            widened: 0,
            via_sizes: BTreeMap::new(),
            zones: vec![],
            routes: vec![],
            vias: vec![],
            via: self.via,
            drill: self.drill,
        };
        let mut sites = BTreeSet::new();
        for n in child(routes, "network_out")?.kids.iter().skip(1) {
            ensure!(n.tag() == "net", "unsupported SES element");
            let name = self.nets.get(n.arg(1)).context("unknown SES net")?;
            for v in n.kids.iter().skip(2) {
                match v.tag() {
                    "wire" => {
                        let p = child(v, "path")?;
                        ensure!(
                            v.all("path").count() == 1
                                && matches!(p.arg(1), "F.Cu" | "B.Cu")
                                && p.kids.len() % 2 == 1
                                && (7..=515).contains(&p.kids.len()),
                            "invalid SES path"
                        );
                        let points = (3..p.kids.len())
                            .step_by(2)
                            .map(|i| point(p, i))
                            .collect::<Result<Vec<_>>>()?;
                        let width_nm: i64 = p.arg(2).parse()?;
                        ensure!(
                            (10000..=10000000).contains(&width_nm)
                                && points.windows(2).all(|p| p[0] != p[1]),
                            "invalid SES trace"
                        );
                        // Never accept neck-downs below the specified trace width. KiCad checks the widened copper.
                        if width_nm < self.width {
                            out.widened += 1;
                        }
                        let width_nm = width_nm.max(self.width);
                        out.routes.push(Route {
                            net: name.clone(),
                            layer: p.arg(1).into(),
                            points,
                            width_nm,
                            vias: vec![],
                        });
                    }
                    "via" => {
                        let q = point(v, 2)?;
                        ensure!(
                            v.arg(1) == "V" && sites.insert(q),
                            "unexpected or duplicate via"
                        );
                        out.vias.push((name.clone(), q));
                    }
                    _ => anyhow::bail!("unsupported SES copper"),
                }
            }
        }
        ensure!(
            (1..=4096).contains(&out.routes.len()) && out.vias.len() <= 4096,
            "empty or excessive SES output"
        );
        Ok(out)
    }
}
impl Copper {
    // Vias can join branched traces, so do not force them onto one polyline.
    pub fn with_vias(&self, src: &str, mut uuid: impl FnMut() -> Result<String>) -> Result<String> {
        let b = root(src)?;
        let mut extra = String::new();
        for (name, point) in &self.vias {
            let [size, drill] = self
                .via_sizes
                .get(name)
                .copied()
                .unwrap_or([self.via, self.drill]);
            let code = b.net_token(name, "via")?;
            writeln!(
                extra,
                r#"(via (at {}) (size {:.6}) (drill {:.6}) (layers "F.Cu" "B.Cu") (net {}) (uuid "{}"))"#,
                edit::point(*point)?,
                size as f64 / 1e6,
                drill as f64 / 1e6,
                code,
                uuid()?
            )?;
        }
        let mut text = src.to_owned();
        text.insert_str(b.r.end - 1, &extra);
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BOARD: &str = r#"(kicad_pcb (version 20241229)(layers (0 "F.Cu" signal)(2 "B.Cu" signal))
        (gr_rect(start 0 0)(end 20 20)(layer "Edge.Cuts"))(net 1 "private")
        (footprint "secret"(layer "F.Cu")(at 10 10 90)
        (pad "1" smd rect(at 1.000001 0 90)(size 1 2)(layers "F.Cu")(net 1 "private"))
        (pad "2" thru_hole circle(at -1 0)(size 1 1)(layers "*.Cu")(net 1 "private"))))"#;
    const SES: &str = "(session board (routes (resolution um 1000)(network_out(net N1 (wire(path F.Cu 200000 10000000 -8999999 10000000 -10000000))(via V 10000000 -10000000)(wire(path B.Cu 250000 10000000 -10000000 10000000 -11000000))))))";
    #[test]
    fn round_trip() {
        let d = design(BOARD, &Value::Null, None).unwrap();
        assert!(d.dsn.contains("0.000 1000.001"));
        assert!(!d.dsn.contains("private") && !d.dsn.contains("secret"));
        let c = d.read(SES).unwrap();
        assert_eq!(c.widened, 1);
        assert_eq!(c.routes[0].width_nm, 250000);
        assert_eq!(c.routes[0].net, "private");
        assert_eq!(c.routes[0].points[0], [10000000, 8999999]);
        assert_eq!(c.vias.len(), 1);
        let text = c.with_vias(BOARD, || Ok("id".into())).unwrap();
        assert!(text.contains("(via (at 10.000000 10.000000)"));
    }
    #[test]
    fn rejects_incompatible_geometry_and_sessions() {
        for invalid in ["gr_arc", "segment", "via"] {
            assert!(design(&BOARD.replace("gr_rect", invalid), &Value::Null, None).is_err());
        }
        let d = design(BOARD, &Value::Null, None).unwrap();
        for (key, value) in [
            ("N1", "N7"),
            ("um 1000", "um 10"),
            ("F.Cu", "In1.Cu"),
            ("-8999999", "1"),
            ("via V", "via W"),
            ("path", "arc"),
            (
                "via V 10000000 -10000000",
                "via V 10000000 -10000000)(via V 10000000 -10000000",
            ),
        ] {
            assert!(d.read(&SES.replace(key, value)).is_err(), "{key}");
        }
    }
}
