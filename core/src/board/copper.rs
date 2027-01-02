//! Remove, reshape or add single tracks and vias. Unmentioned copper keeps its
//! exact text.
use super::edit::apply;
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct CopperEdit {
    /// UUIDs of saved segments, arcs, vias or pours.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<TrackEdit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vias: Vec<ViaEdit>,
    /// Changes of saved pours. New ones are added with `zones` of a draft.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<super::ZoneEdit>,
}
/// With `id`, change the given fields of a saved segment. Without it, add one.
#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct TrackEdit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_nm: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<[[i64; 2]; 2]>,
}
/// With `id`, change the given fields of a saved via. Without it, add a through via.
#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct ViaEdit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xy_nm: Option<[i64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_nm: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drill_nm: Option<i64>,
}

impl CopperEdit {
    pub fn len(&self) -> usize {
        self.remove.len() + self.tracks.len() + self.vias.len() + self.zones.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Locked copper and members of groups, tuning patterns and other generated
/// items stay as they are.
pub(super) fn fixed_ids<'a>(n: &Node<'a>) -> BTreeSet<&'a str> {
    let members = n
        .all("group")
        .chain(n.all("generated"))
        .flat_map(|g| g.all("members"))
        .flat_map(|m| (1..m.kids.len()).map(move |i| m.arg(i)));
    n.kids
        .iter()
        .filter(|v| matches!(v.tag(), "segment" | "arc" | "via" | "zone") && locked(v))
        .map(|v| v.field("uuid"))
        .chain(members)
        .collect()
}

fn mm([x, y]: [i64; 2]) -> String {
    format!("{:.6} {:.6}", x as f64 / 1e6, y as f64 / 1e6)
}
fn number(v: i64) -> String {
    format!("{:.6}", v as f64 / 1e6)
}

pub fn edit_copper(
    s: &str,
    edit: &CopperEdit,
    mut uuid: impl FnMut() -> Result<String>,
) -> Result<String> {
    if edit.is_empty() {
        return Ok(s.to_owned());
    }
    ensure!(edit.len() <= 1024, "too many copper edits");
    let n = root(s)?;
    editable(&n)?;
    let fixed = fixed_ids(&n);
    let mut used = BTreeSet::new();
    let mut find = |id: &str| -> Result<&Node> {
        ensure!(
            !id.is_empty() && used.insert(id.to_owned()),
            "duplicate or empty copper ID"
        );
        let mut found = n.kids.iter().filter(|v| v.field("uuid") == id);
        let v = found
            .next()
            .filter(|v| matches!(v.tag(), "segment" | "arc" | "via" | "zone"))
            .with_context(|| format!("no saved track, via or pour {id}"))?;
        ensure!(found.next().is_none(), "ambiguous copper ID {id}");
        ensure!(
            !fixed.contains(id),
            "{} {id} is locked or grouped",
            if v.tag() == "zone" {
                "pour"
            } else {
                "track or via"
            }
        );
        Ok(v)
    };
    let mut patches = vec![];
    let mut pours: super::edit::Patches = vec![];
    let mut extra = String::new();
    let mut set = |v: &Node, key: &str, value: String| -> Result<()> {
        let f = v
            .all(key)
            .next()
            .with_context(|| format!("missing {key}"))?;
        let (first, last) = (f.kids.get(1), f.kids.last());
        let (a, b) = first.zip(last).context("empty copper field")?;
        patches.push((a.r.start..b.r.end, value));
        Ok(())
    };
    let coordinate = |p: [i64; 2]| -> Result<[i64; 2]> {
        ensure!(
            p.iter().all(|v| v.abs() < 2_100_000_000),
            "coordinate out of range"
        );
        Ok(p)
    };
    let has_layer = |name: &str| {
        n.all("layers")
            .any(|l| l.kids.iter().any(|a| a.arg(1) == name))
    };
    for t in &edit.tracks {
        if let Some([a, b]) = t.points {
            coordinate(a)?;
            coordinate(b)?;
            ensure!(a != b, "zero length track");
        }
        ensure!(
            t.width_nm
                .is_none_or(|w| (10_000..=10_000_000).contains(&w)),
            "invalid track width"
        );
        if let Some(id) = &t.id {
            let v = find(id)?;
            ensure!(v.tag() == "segment", "only straight tracks can be reshaped");
            ensure!(
                t.net.is_none() && t.layer.is_none(),
                "a saved track keeps its net and layer"
            );
            ensure!(
                t.points.is_some() || t.width_nm.is_some(),
                "empty track edit"
            );
            if let Some([a, b]) = t.points {
                set(v, "start", mm(a))?;
                set(v, "end", mm(b))?;
            }
            if let Some(w) = t.width_nm {
                set(v, "width", number(w))?;
            }
            continue;
        }
        let (Some(net), Some(layer), Some(width), Some([a, b])) =
            (&t.net, &t.layer, t.width_nm, t.points)
        else {
            anyhow::bail!("a new track needs net, layer, width_nm and points")
        };
        ensure!(
            super::router::LAYERS.contains(&layer.as_str()) && has_layer(layer),
            "unsupported track layer"
        );
        extra.push_str(&format!(
            "\n (segment (start {}) (end {}) (width {}) (layer \"{layer}\") (net {}) (uuid \"{}\"))",
            mm(a), mm(b), number(width), n.net_token(net, "track")?, uuid()?
        ));
    }
    for t in &edit.vias {
        if let Some(p) = t.xy_nm {
            coordinate(p)?;
        }
        let sizes = |size: i64, drill: i64| -> Result<()> {
            ensure!(
                (10_000..size).contains(&drill) && size <= 10_000_000,
                "invalid via size or drill"
            );
            Ok(())
        };
        if let Some(id) = &t.id {
            let v = find(id)?;
            ensure!(v.tag() == "via", "{id} is not a via");
            ensure!(t.net.is_none(), "a saved via keeps its net");
            ensure!(
                t.xy_nm.is_some() || t.size_nm.is_some() || t.drill_nm.is_some(),
                "empty via edit"
            );
            if t.size_nm.is_some() || t.drill_nm.is_some() {
                sizes(
                    t.size_nm.map_or_else(|| nm(v.field("size")), Ok)?,
                    t.drill_nm.map_or_else(|| nm(v.field("drill")), Ok)?,
                )?;
            }
            for (key, value) in [
                ("at", t.xy_nm.map(mm)),
                ("size", t.size_nm.map(number)),
                ("drill", t.drill_nm.map(number)),
            ] {
                if let Some(value) = value {
                    set(v, key, value)?;
                }
            }
            continue;
        }
        let (Some(net), Some(xy), Some(size), Some(drill)) =
            (&t.net, t.xy_nm, t.size_nm, t.drill_nm)
        else {
            anyhow::bail!("a new via needs net, xy_nm, size_nm and drill_nm")
        };
        sizes(size, drill)?;
        extra.push_str(&format!(
            "\n (via (at {}) (size {}) (drill {}) (layers \"F.Cu\" \"B.Cu\") (net {}) (uuid \"{}\"))",
            mm(xy), number(size), number(drill), n.net_token(net, "via")?, uuid()?
        ));
    }
    for t in &edit.zones {
        let v = find(&t.id)?;
        ensure!(v.tag() == "zone", "{} is not a pour", t.id);
        pours.extend(super::zone::patches(&n, v, t)?);
    }
    for id in &edit.remove {
        let v = find(id)?;
        ensure!(
            v.tag() != "zone" || v.all("keepout").next().is_none(),
            "rule area {id} can only be removed in KiCad"
        );
        pours.push((v.r.clone(), String::new()));
    }
    patches.extend(pours);
    let end = n.r.end - 1;
    patches.push((end..end, extra));
    apply(s, patches)
}
