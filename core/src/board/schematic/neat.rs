//! Readable sheets: text that is clear of symbols, wires and other text, and
//! labelled frames around the parts of one function.
use super::*;

pub(super) type Area = [[f64; 2]; 2];

pub(super) fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
pub(super) fn two(v: &Value) -> [f64; 2] {
    [0, 1].map(|i| v[i].as_f64().unwrap_or(0.))
}
fn meets(a: &Area, b: &Area) -> bool {
    (0..2).all(|i| a[0][i] + 0.05 < b[1][i] && b[0][i] + 0.05 < a[1][i])
}
pub(super) fn join(a: Area, b: Area) -> Area {
    [
        [0, 1].map(|i| a[0][i].min(b[0][i])),
        [0, 1].map(|i| a[1][i].max(b[1][i])),
    ]
}
/// The room one line of text takes. `side` is 0 centred, 1 to the right of the
/// point and -1 to the left of it. `lift` is 1 when the text stands on the point.
fn line(at: [f64; 2], chars: usize, size: f64, side: i8, upright: bool, lift: bool) -> Area {
    let long = chars as f64 * size * 0.95;
    let from = match side {
        1 => 0.,
        -1 => -long,
        _ => -long / 2.,
    };
    let (low, high) = if lift {
        (-size * 1.4, 0.)
    } else {
        (-size * 0.7, size * 0.7)
    };
    if upright {
        [
            [at[0] + low, at[1] - from - long],
            [at[0] + high, at[1] - from],
        ]
    } else {
        [
            [at[0] + from, at[1] + low],
            [at[0] + from + long, at[1] + high],
        ]
    }
}
fn side_of(v: &Value) -> i8 {
    let has = |k: &str| list(&v["justify"]).iter().any(|j| j == k);
    i8::from(has("left")) - i8::from(has("right"))
}
fn chars(v: &Value) -> usize {
    v["text"].as_str().unwrap_or_default().chars().count()
}
/// A field turns with its symbol, and KiCad keeps it readable from the left or below.
pub(super) fn field_area(symbol: &Value, f: &Value) -> Area {
    // Where the text runs on the sheet before KiCad turns it upright.
    let turn = f["angle"].as_f64().unwrap_or(0.).to_radians();
    let [dx, dy] = pin_xy(
        &json!({"angle":symbol["angle"],"mirror":symbol["mirror"]}),
        [turn.cos(), turn.sin()],
    );
    let upright = dy.abs() > dx.abs();
    let side = if if upright { dy > 0. } else { dx < 0. } {
        -side_of(f)
    } else {
        side_of(f)
    };
    let size = f["size"].as_f64().unwrap_or(1.27);
    line(two(&f["xy"]), chars(f), size, side, upright, false)
}
pub(super) fn label_area(a: &Value) -> Area {
    let angle = a["angle"].as_f64().unwrap_or(0.).rem_euclid(360.);
    let size = a["size"].as_f64().unwrap_or(1.27);
    let side = if a["kind"] == "text" {
        side_of(a)
    } else if matches!(angle as i64, 180 | 270) {
        -1
    } else {
        1
    };
    // A flag has a border around its text, with the wire at its middle.
    let flag = matches!(
        a["kind"].as_str(),
        Some("global_label" | "hierarchical_label")
    );
    let upright = angle.rem_euclid(180.) == 90.;
    let long = chars(a) + if flag { 2 } else { 0 };
    let mut area = line(two(&a["xy"]), long, size, side, upright, !flag);
    if flag {
        // The border stands 1.4 mm from the middle for text of the usual size.
        area[0][usize::from(!upright)] -= size * 0.4;
        area[1][usize::from(!upright)] += size * 0.4;
    }
    area
}

struct Thing {
    name: String,
    /// The symbol a text or body belongs to.
    owner: String,
    kind: &'static str,
    area: Area,
}
fn things(sheet: &Value) -> Vec<Thing> {
    let mut out = vec![];
    for s in list(&sheet["symbols"]) {
        let owner = s["ref"].as_str().unwrap_or_default().to_owned();
        let def = list(&sheet["defs"]).iter().find(|d| d["lib"] == s["lib"]);
        if let Some(e) = def.and_then(|d| extent(d, s, s["unit"].as_f64().unwrap_or(1.) as u64)) {
            out.push(Thing {
                name: owner.clone(),
                owner: owner.clone(),
                kind: "symbol",
                area: e.all,
            });
        }
        for f in list(&s["fields"]) {
            let what = f["name"].as_str().unwrap_or("text").to_lowercase();
            let name = if owner.starts_with('#') {
                f["text"].as_str().unwrap_or_default().to_owned()
            } else {
                format!("the {what} of {owner}")
            };
            out.push(Thing {
                name,
                owner: owner.clone(),
                kind: "field",
                area: field_area(s, f),
            });
        }
    }
    for w in list(&sheet["wires"]) {
        for p in list(&w["points"]).windows(2) {
            let (a, b) = (two(&p[0]), two(&p[1]));
            let area = join([a, a], [b, b]);
            // A thin box, so that text beside the wire is fine.
            let area = [area[0].map(|v| v - 0.1), area[1].map(|v| v + 0.1)];
            out.push(Thing {
                name: "a wire".into(),
                owner: String::new(),
                kind: "wire",
                area,
            });
        }
    }
    for a in list(&sheet["annotations"]) {
        if a["kind"]
            .as_str()
            .is_some_and(|k| k.ends_with("label") || k == "text")
        {
            let name = format!("label {}", a["text"].as_str().unwrap_or_default());
            out.push(Thing {
                name,
                owner: String::new(),
                kind: "label",
                area: label_area(a),
            });
        }
    }
    out
}

/// Move the reference and value of the named symbols to a free place where they
/// lie on something else. Text that is clear stays.
pub(super) fn tidy(s: &str, refs: &HashSet<String>) -> Result<String> {
    let n = root(s)?;
    let sheet = scene(s)?;
    let mut all = things(&sheet);
    let mut patches = vec![];
    for v in list(&sheet["symbols"]) {
        let r = v["ref"].as_str().unwrap_or_default();
        if !refs.contains(r) || r.starts_with('#') || v["locked"] == true {
            continue;
        }
        let mine = |t: &Thing| t.owner == r && t.kind == "field";
        let clear = |areas: &[Area]| {
            !all.iter()
                .any(|t| !mine(t) && areas.iter().any(|a| meets(a, &t.area)))
        };
        let now: Vec<Area> = all.iter().filter(|t| mine(t)).map(|t| t.area).collect();
        if clear(&now) {
            continue;
        }
        let texts = ["Reference", "Value"].map(|k| {
            list(&v["fields"])
                .iter()
                .find(|f| f["name"] == k)
                .map(|f| (chars(f), f["size"].as_f64().unwrap_or(1.)))
        });
        let [Some(name), Some(value)] = texts else {
            continue;
        };
        let unit = v["unit"].as_f64().unwrap_or(1.) as u64;
        let Some(e) = list(&sheet["defs"])
            .iter()
            .find(|d| d["lib"] == v["lib"])
            .and_then(|d| extent(d, v, unit))
        else {
            continue;
        };
        const GAP: f64 = 1.27;
        const LINE: f64 = 1.778;
        let [lo, hi] = e.all;
        let mid = [0, 1].map(|i| ((e.body[0][i] + e.body[1][i]) / 2. / GAP).round() * GAP);
        let mut spots = vec![field_spots(&e)];
        for k in 0..4 {
            let far = GAP * (1 + k) as f64;
            for dx in [0., -2. * GAP, 2. * GAP] {
                let x = mid[0] + dx;
                spots.push(([[x, lo[1] - far - LINE], [x, lo[1] - far]], 0));
                spots.push(([[x, hi[1] + far], [x, hi[1] + far + LINE]], 0));
            }
            for dy in [0., -2. * GAP, 2. * GAP] {
                let (a, b) = (mid[1] + dy - LINE / 2., mid[1] + dy + LINE / 2.);
                spots.push(([[hi[0] + far, a], [hi[0] + far, b]], 1));
                spots.push(([[lo[0] - far, a], [lo[0] - far, b]], -1));
            }
        }
        let found = spots.into_iter().find_map(|(at, side)| {
            let areas = [
                line(at[0], name.0, name.1, side, false, false),
                line(at[1], value.0, value.1, side, false, false),
            ];
            clear(&areas).then_some((at, side, areas))
        });
        let Some((at, side, areas)) = found else {
            continue;
        };
        let node = n
            .all("symbol")
            .find(|k| k.field("uuid") == v["id"])
            .context("symbol")?;
        let (turn, justify) = turned_text(&json!({"angle":v["angle"],"mirror":v["mirror"]}), side);
        for (key, p) in [("Reference", at[0]), ("Value", at[1])] {
            let field = node
                .all("property")
                .find(|f| f.arg(1) == key)
                .context("field")?;
            let place = field.all("at").next().context("field position")?;
            let p = point(p.map(|v| (v * 1e6).round() as i64))?;
            patches.push((place.r.clone(), format!("(at {p} {turn})")));
            for e in field.all("effects") {
                patches.extend(e.all("justify").map(|j| (j.r.clone(), String::new())));
                let end = e.r.end - 1;
                patches.push((end..end, justify.to_owned()));
            }
        }
        all.retain(|t| !(t.owner == r && t.kind == "field"));
        for area in areas {
            all.push(Thing {
                name: format!("the text of {r}"),
                owner: r.to_owned(),
                kind: "field",
                area,
            });
        }
    }
    apply(s, patches)
}

/// Text of the named symbols, and labels, that lie on something else.
pub fn crowded_text(s: &str, refs: &HashSet<String>) -> Result<Vec<Value>> {
    let sheet = scene(s)?;
    let all = things(&sheet);
    let mut out: Vec<Value> = vec![];
    for (i, a) in all.iter().enumerate() {
        for b in &all[..i] {
            let (text, other) = if matches!(a.kind, "field" | "label") {
                (a, b)
            } else {
                (b, a)
            };
            let same = !text.owner.is_empty() && text.owner == other.owner;
            // Labels and power names belong on their wires.
            let on_wire =
                other.kind == "wire" && (text.kind == "label" || text.owner.starts_with('#'));
            let known = refs.is_empty() || [a, b].iter().any(|t| refs.contains(&t.owner));
            if !matches!(text.kind, "field" | "label")
                || same
                || on_wire
                || !known
                || !meets(&a.area, &b.area)
            {
                continue;
            }
            let message = format!("{} lies on {}", text.name, other.name);
            if out.iter().all(|v| v["message"] != message) {
                out.push(json!({"kind":"crowded_text","at_mm":text.area[0].map(|v| (v * 100.).round() / 100.),"message":message}));
            }
        }
    }
    out.truncate(20);
    Ok(out)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    /// What the parts do together, such as MCU Reset.
    pub title: String,
    /// References on this sheet. None removes the frame with this title.
    #[serde(default)]
    pub parts: Vec<String>,
}
const MARGIN: f64 = 2.54;
const TITLE: f64 = 2.54;
/// From the corner of a frame to the lower left end of its title.
const INSET: [f64; 2] = [1.27, 3.81];

/// The frame below a title, found by its corner.
fn frame_of<'a, 'b>(n: &'a Node<'b>, title: &Node) -> Option<&'a Node<'b>> {
    let at = xy(title, "at");
    n.all("rectangle").find(|r| {
        let (a, b) = (xy(r, "start"), xy(r, "end"));
        (0..2).all(|i| (a[i].min(b[i]) + INSET[i] - at[i]).abs() < 0.01)
    })
}
/// Titles with their frames.
fn frames(n: &Node) -> Vec<(String, Area)> {
    n.all("text")
        .filter_map(|t| {
            let r = frame_of(n, t)?;
            let (a, b) = (xy(r, "start"), xy(r, "end"));
            let title = t.kids.get(1).and_then(|k| serde_json::from_str(k.s).ok())?;
            Some((title, join([a, a], [b, b])))
        })
        .collect()
}
/// Where the frames and their titles stand in the file.
pub(super) fn frame_marks(n: &Node) -> HashSet<usize> {
    n.all("text")
        .filter_map(|t| Some([t.r.start, frame_of(n, t)?.r.start]))
        .flatten()
        .collect()
}
pub(super) fn title_width(title: &str) -> f64 {
    title.chars().count() as f64 * TITLE + 2. * INSET[0]
}
pub(super) fn drawn_frame(
    title: &str,
    [lo, hi]: Area,
    uuid: &mut dyn FnMut() -> Result<String>,
) -> Result<String> {
    let p = |v: [f64; 2]| point(v.map(|v| (v * 1e6).round() as i64));
    Ok(format!(
        "\n (rectangle (start {}) (end {}) (stroke (width 0.508) (type solid) (color 0 0 194 1)) (fill (type none)) (uuid \"{}\"))\n (text {} (exclude_from_sim no) (at {} 0) (effects (font (size {TITLE} {TITLE}) (bold yes) (color 0 0 194 1)) (justify left bottom)) (uuid \"{}\"))",
        p(lo)?,
        p(hi)?,
        uuid()?,
        quoted(title)?,
        p([lo[0] + INSET[0], lo[1] + INSET[1]])?,
        uuid()?
    ))
}
/// Saved frames that `groups` does not name, with the parts inside them.
fn kept(n: &Node, all: &[Thing], groups: &[Group]) -> Vec<(Group, Area)> {
    frames(n)
        .into_iter()
        .filter(|(title, _)| groups.iter().all(|g| g.title.trim() != title))
        .map(|(title, area)| {
            let parts = all
                .iter()
                .filter(|t| t.kind == "symbol" && !t.owner.starts_with('#'))
                .filter(|t| within(&t.area, &area))
                .map(|t| t.owner.clone())
                .collect();
            (Group { title, parts }, area)
        })
        .filter(|(g, _)| !g.parts.is_empty())
        .collect()
}
fn within(a: &Area, b: &Area) -> bool {
    (0..2).all(|k| b[0][k] <= a[0][k] + 0.01 && a[1][k] <= b[1][k] + 0.01)
}
/// All blocks of a sheet: the saved ones from top to bottom, then the named ones.
pub(super) fn blocks(n: &Node, sheet: &Value, groups: &[Group]) -> Vec<Group> {
    let mut old = kept(n, &things(sheet), groups);
    old.sort_by(|a, b| {
        let key = |v: &Area| ((v[0][1] / 25.).round(), v[0][0]);
        let (a, b) = (key(&a.1), key(&b.1));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
    let named = groups
        .iter()
        .filter(|g| !g.parts.is_empty())
        .map(|g| Group {
            title: g.title.trim().to_owned(),
            parts: g.parts.clone(),
        });
    old.into_iter().map(|b| b.0).chain(named).collect()
}
/// Draw a frame with a title around each group, or move one that is there.
/// The other frames grow when something was added to the parts inside them.
pub(super) fn frame(
    s: &str,
    groups: &[Group],
    uuid: &mut dyn FnMut() -> Result<String>,
) -> Result<String> {
    let n = root(s)?;
    if groups.is_empty() && frames(&n).is_empty() {
        return Ok(s.to_owned());
    }
    let sheet = scene(s)?;
    let all = things(&sheet);
    let kept = kept(&n, &all, groups);
    let nm = |v: &Value| [0, 1].map(|i| (v[i].as_f64().unwrap_or(0.) * 1e6).round() as i64);
    // Which net pieces lead to which symbols, to take power symbols and wires along.
    let mut nets: Vec<HashSet<[i64; 2]>> = vec![];
    for w in list(&sheet["wires"]) {
        let mut set: HashSet<_> = list(&w["points"]).iter().map(nm).collect();
        let (touching, rest) = nets
            .into_iter()
            .partition::<Vec<_>, _>(|k| !k.is_disjoint(&set));
        nets = rest;
        touching.into_iter().for_each(|k| set.extend(k));
        nets.push(set);
    }
    let pins = |v: &Value| -> Vec<[i64; 2]> {
        list(&v["pins"])
            .iter()
            .filter_map(|k| serde_json::from_value(k["xy_nm"].clone()).ok())
            .collect()
    };
    let mut patches = vec![];
    let mut extra = String::new();
    let mut seen = HashSet::new();
    let wanted = groups.iter().map(|g| (g, None));
    for (g, was) in wanted.chain(kept.iter().map(|(g, a)| (g, Some(a)))) {
        let title = g.title.trim();
        ensure!(
            !title.is_empty() && title.chars().count() <= 48 && seen.insert(title),
            "a group needs its own title of 1 to 48 characters"
        );
        let quoted_title = quoted(title)?;
        let mut drop_old = || {
            for t in n
                .all("text")
                .filter(|t| t.kids.get(1).is_some_and(|k| k.s == quoted_title))
            {
                if let Some(r) = frame_of(&n, t) {
                    patches.push((t.r.clone(), String::new()));
                    patches.push((r.r.clone(), String::new()));
                }
            }
        };
        if g.parts.is_empty() {
            drop_old();
            continue;
        }
        let inside = |r: &Value| g.parts.iter().any(|p| r == p.as_str());
        for p in &g.parts {
            ensure!(
                list(&sheet["symbols"])
                    .iter()
                    .any(|s| s["ref"] == p.as_str()),
                "group {title}: {p} is not on this sheet"
            );
        }
        let mut names: HashSet<String> = g.parts.iter().cloned().collect();
        let mine: HashSet<[i64; 2]> = list(&sheet["symbols"])
            .iter()
            .filter(|s| inside(&s["ref"]))
            .flat_map(pins)
            .collect();
        let others: HashSet<[i64; 2]> = list(&sheet["symbols"])
            .iter()
            .filter(|s| {
                !inside(&s["ref"]) && !s["ref"].as_str().is_some_and(|r| r.starts_with('#'))
            })
            .flat_map(pins)
            .collect();
        let mut points = mine.clone();
        let own: Vec<_> = nets
            .iter()
            .filter(|k| !k.is_disjoint(&mine) && k.is_disjoint(&others))
            .collect();
        own.iter().for_each(|k| points.extend(*k));
        for s in list(&sheet["symbols"]) {
            let r = s["ref"].as_str().unwrap_or_default();
            if r.starts_with('#') && pins(s).iter().any(|p| points.contains(p)) {
                names.insert(r.to_owned());
            }
        }
        let mut areas: Vec<Area> = all
            .iter()
            .filter(|t| names.contains(&t.owner))
            .map(|t| t.area)
            .collect();
        areas.extend(points.iter().map(|p| [p.map(|v| v as f64 / 1e6); 2]));
        areas.extend(
            list(&sheet["annotations"])
                .iter()
                .filter(|a| {
                    a["kind"].as_str().is_some_and(|k| k.ends_with("label"))
                        && points.contains(&nm(&a["xy"]))
                })
                .map(label_area),
        );
        let area = areas.into_iter().reduce(join).context("empty group")?;
        let grid = |v: f64, up: bool| {
            let k = v / 1.27;
            (if up { k.ceil() } else { k.floor() }) * 1.27
        };
        let mut lo = [
            grid(area[0][0] - MARGIN, false),
            grid(area[0][1] - MARGIN - 3.81, false),
        ];
        let wide = title_width(title);
        let mut hi = [
            grid((area[1][0] + MARGIN).max(lo[0] + wide), true),
            grid(area[1][1] + MARGIN, true),
        ];
        if let Some(was) = was {
            if within(&[lo, hi], was) {
                continue;
            }
            [lo, hi] = join([lo, hi], *was);
        }
        drop_old();
        extra.push_str(&drawn_frame(title, [lo, hi], uuid)?);
    }
    let end = n.r.end - 1;
    patches.push((end..end, extra));
    apply(s, patches)
}
/// Frames that overlap or cut a symbol, and parts of a larger sheet in no frame.
pub fn grouping(s: &str) -> Result<Value> {
    const LARGE: usize = 8;
    let n = root(s)?;
    let frames = frames(&n);
    let sheet = scene(s)?;
    let bodies: Vec<Thing> = things(&sheet)
        .into_iter()
        .filter(|t| t.kind == "symbol" && !t.owner.starts_with('#'))
        .collect();
    let mut found = vec![];
    for (i, (title, a)) in frames.iter().enumerate() {
        for (other, b) in &frames[..i] {
            if meets(a, b) {
                let by = [0, 1].map(|k| a[1][k].min(b[1][k]) - a[0][k].max(b[0][k]));
                let axis = usize::from(by[1] < by[0]);
                found.push(json!({"groups":[other,title],"message":format!("The frames {other} and {title} overlap. Move the parts of one at least {:.2} mm {}, then send the group again", ((by[axis] + 2.54) / 1.27).ceil() * 1.27, ["sideways", "up or down"][axis])}));
            }
        }
        for t in &bodies {
            let whole = (0..2).all(|k| a[0][k] <= t.area[0][k] && t.area[1][k] <= a[1][k]);
            if meets(a, &t.area) && !whole {
                found.push(json!({"groups":[title],"symbols":[t.owner],"message":format!("The frame {title} cuts through {}. Send the group again with its parts", t.owner)}));
            }
        }
    }
    let mut out =
        json!({"groups":frames.iter().map(|f| &f.0).collect::<Vec<_>>(),"overlaps":found});
    let refs: std::collections::BTreeSet<&str> = bodies.iter().map(|t| t.owner.as_str()).collect();
    if refs.len() >= LARGE {
        let open: std::collections::BTreeSet<&str> = bodies
            .iter()
            .filter(|t| !frames.iter().any(|(_, a)| meets(a, &t.area)))
            .map(|t| t.owner.as_str())
            .collect();
        out["ungrouped"] = json!(open);
    }
    Ok(out)
}
