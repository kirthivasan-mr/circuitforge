//! Put a footprint on the other side of the board, as KiCad's Flip does. Local
//! positions are mirrored top to bottom around the anchor; `edit_pcb` adds the
//! half turn that makes it a left to right flip.
use super::edit::{Patches, apply, point};
use super::*;

/// The layer on the other side. Inner layers change places in the stack.
fn other(layer: &str, inner: usize) -> Option<String> {
    if let Some(k) = layer
        .strip_prefix("In")
        .and_then(|l| l.strip_suffix(".Cu"))
        .and_then(|k| k.parse::<usize>().ok())
    {
        return ((1..=inner).contains(&k) && 2 * k != inner + 1)
            .then(|| format!("In{}.Cu", inner + 1 - k));
    }
    let swap = |a, b| layer.strip_prefix(a).map(|rest| format!("{b}{rest}"));
    swap("F.", "B.").or_else(|| swap("B.", "F."))
}
fn angle(at: &Node, from: f64, patches: &mut Patches) -> Result<()> {
    let old = at.arg(3);
    let a = if old.is_empty() {
        0.
    } else {
        old.parse::<f64>()?
    };
    ensure!(a.is_finite() && a.abs() <= 360., "unsupported angle");
    let next = (from - a + 180.).rem_euclid(360.) - 180.;
    patches.push((
        at.kids[2].r.end..at.kids.get(3).unwrap_or(&at.kids[2]).r.end,
        format!(" {next:.6}"),
    ));
    Ok(())
}
/// Mirror one coordinate pair: local ones around 0, board ones around the anchor.
fn mirror(n: &Node, about: i64, patches: &mut Patches) -> Result<()> {
    let [_, y] = pos(n)?;
    let new = 2 * about - y;
    if new != y {
        patches.push((n.kids[2].r.clone(), format!("{:.6}", new as f64 / 1e6)));
    }
    Ok(())
}
fn layers(n: &Node, inner: usize, patches: &mut Patches) -> bool {
    let mut changed = false;
    for l in n.all("layer").chain(n.all("layers")) {
        for name in l.kids.iter().skip(1) {
            if let Some(new) = other(name.s.trim_matches('"'), inner) {
                patches.push((name.r.clone(), format!("\"{new}\"")));
                changed = true;
            }
        }
    }
    changed
}
/// Text on a side of the board reads mirrored from the other one.
fn text(n: &Node, sided: bool, patches: &mut Patches) -> Result<()> {
    if !sided {
        return Ok(());
    }
    let Some(effects) = n.all("effects").next() else {
        return Ok(());
    };
    let Some(j) = effects.all("justify").next() else {
        let end = effects.r.end - 1;
        patches.push((end..end, " (justify mirror)".into()));
        return Ok(());
    };
    match j.kids.iter().find(|k| k.s == "mirror") {
        Some(_) if j.kids.len() == 2 => patches.push((j.r.clone(), String::new())),
        Some(k) => patches.push((k.r.clone(), String::new())),
        None => {
            let end = j.r.end - 1;
            patches.push((end..end, " mirror".into()));
        }
    }
    Ok(())
}
/// Every point of a drawing: start, mid, end, center and polygon corners.
fn shape(n: &Node, about: i64, patches: &mut Patches) -> Result<()> {
    for key in ["start", "mid", "end", "center"] {
        for p in n.all(key) {
            mirror(p, about, patches)?;
        }
    }
    for pts in n.all("pts") {
        for p in pts.kids.iter().skip(1) {
            match p.tag() {
                "xy" => mirror(p, about, patches)?,
                "arc" => shape(p, about, patches)?,
                _ => anyhow::bail!("unsupported outline point"),
            }
        }
    }
    Ok(())
}
fn footprint(f: &Node, inner: usize, patches: &mut Patches) -> Result<()> {
    let name = f
        .all("property")
        .find(|p| p.arg(1) == "Reference")
        .map_or("this part", |p| p.arg(2));
    let at = f.all("at").next().context("missing pose")?;
    let [_, y] = pos(at)?;
    angle(at, 0., patches)?;
    layers(f, inner, patches);
    for item in &f.kids {
        match item.tag() {
            "property" | "fp_text" => {
                // Some properties are plain data without a place.
                if let Some(at) = item.all("at").next() {
                    mirror(at, 0, patches)?;
                    angle(at, 180., patches)?;
                }
                let sided = layers(item, inner, patches);
                text(item, sided, patches)?;
            }
            "fp_text_box" => {
                shape(item, 0, patches)?;
                if let Some(a) = item.all("angle").next() {
                    let next = (180. - a.arg(1).parse::<f64>()?).rem_euclid(360.);
                    patches.push((a.kids[1].r.clone(), format!("{next:.6}")));
                }
                let sided = layers(item, inner, patches);
                text(item, sided, patches)?;
            }
            "fp_line" | "fp_rect" | "fp_arc" | "fp_circle" | "fp_poly" | "fp_curve" => {
                shape(item, 0, patches)?;
                layers(item, inner, patches);
            }
            "point" => {
                if let Some(at) = item.all("at").next() {
                    mirror(at, 0, patches)?;
                }
                layers(item, inner, patches);
            }
            "pad" => {
                ensure!(
                    item.all("padstack").next().is_none() && item.all("teardrops").next().is_none(),
                    "{name} has pads with a custom stack or teardrops. Flip it in KiCad"
                );
                let at = item.all("at").next().context("missing pad pose")?;
                mirror(at, 0, patches)?;
                angle(at, 0., patches)?;
                layers(item, inner, patches);
                for d in item.all("drill").flat_map(|d| d.all("offset")) {
                    mirror(d, 0, patches)?;
                }
                for d in item.all("rect_delta") {
                    mirror(d, 0, patches)?;
                }
                for c in item.all("chamfer") {
                    for k in c.kids.iter().skip(1) {
                        let new = match k.s {
                            "top_left" => "bottom_left",
                            "top_right" => "bottom_right",
                            "bottom_left" => "top_left",
                            "bottom_right" => "top_right",
                            _ => anyhow::bail!("unsupported pad chamfer"),
                        };
                        patches.push((k.r.clone(), new.into()));
                    }
                }
                for g in item.all("primitives").flat_map(|p| p.kids.iter().skip(1)) {
                    shape(g, 0, patches)?;
                }
            }
            // Stored in board coordinates.
            "zone" => {
                for p in item.all("polygon").chain(item.all("filled_polygon")) {
                    shape(p, y, patches)?;
                    layers(p, inner, patches);
                }
                layers(item, inner, patches);
            }
            "dimension" | "table" | "image" | "barcode" => {
                anyhow::bail!("{name} contains a {}. Flip it in KiCad", item.tag())
            }
            _ => (),
        }
    }
    Ok(())
}
/// Flip these footprints. Their position stays, and a later half turn in
/// `edit_pcb` finishes the flip.
pub fn flip(s: &str, ids: &[&str]) -> Result<String> {
    if ids.is_empty() {
        return Ok(s.to_owned());
    }
    let n = root(s)?;
    editable(&n)?;
    let inner = n
        .all("layers")
        .flat_map(|l| &l.kids)
        .filter(|l| l.arg(1).starts_with("In") && l.arg(1).ends_with(".Cu"))
        .count();
    let mut patches = vec![];
    for id in ids {
        let mut found = n.all("footprint").filter(|f| f.field("uuid") == *id);
        let f = found.next().context("unknown footprint")?;
        ensure!(!id.is_empty() && found.next().is_none(), "ambiguous ID");
        ensure!(
            !locked(f) && !has_outline(f) && !n.all("group").any(|g| g.s.contains(id)),
            "locked, grouped or board-edge footprints cannot be flipped"
        );
        point(pos(f.all("at").next().context("missing pose")?)?)?;
        footprint(f, inner, &mut patches)?;
    }
    apply(s, patches)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flipping_twice_restores_the_part() {
        let source = r#"(kicad_pcb (version 20260206) (layers (0 "F.Cu" signal) (4 "In1.Cu" signal) (6 "In2.Cu" signal) (2 "B.Cu" signal))
     (footprint "X:Y" (layer "F.Cu") (uuid "f") (at 10 20 90) (property "Filter" "R_*")
      (property "Reference" "R1" (at 0 -2 90) (layer "F.SilkS") (uuid "t") (effects (font (size 1 1))))
      (fp_line (start -1 0.5) (end 1 0.5) (layer "F.CrtYd") (uuid "l"))
      (fp_line (start -1 1) (end 1 1) (layer "In1.Cu") (uuid "i"))
      (pad "1" smd rect (at -1 0.25 90) (size 1 2) (layers "F.Cu" "F.Mask") (uuid "p"))))"#;
        let once = flip(source, &["f"]).unwrap();
        for layer in ["B.Cu", "B.SilkS", "B.CrtYd", "B.Mask", "In2.Cu"] {
            assert!(once.contains(&format!("\"{layer}\"")), "{layer}: {once}");
        }
        assert!(once.contains("mirror"), "{once}");
        let back = flip(&once, &["f"]).unwrap();
        // Numbers are written with six decimals, so compare their values.
        let plain = |s: &str| -> Vec<String> {
            s.split_whitespace()
                .map(|w| {
                    let bare = w.trim_matches(|c| c == '(' || c == ')');
                    bare.parse::<f64>()
                        .map_or(w.to_owned(), |v| (v + 0.).to_string())
                })
                .collect()
        };
        let front = scene(&back).unwrap();
        assert_eq!(front, scene(source).unwrap());
        assert!(!plain(&back).iter().any(|w| w.contains("B.Mask")));
    }
}
