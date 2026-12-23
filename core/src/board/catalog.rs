//! Read installed symbol files without retaining their source in the index.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Entry {
    pub lib: String,
    pub description: String,
    pub keywords: String,
    pub footprint: String,
    pub ki_fp_filters: String,
    pub prefix: String,
    pub value: String,
    pub pin_count: usize,
    pub units: usize,
    pub power: bool,
    pub kind: String,
}
pub fn kind(id: &str) -> &'static str {
    let name = id.strip_prefix("Device:").unwrap_or_default();
    let family = name.split('_').next().unwrap_or("");
    match (id, family) {
        ("CircuitForge:Resistor", _) | (_, "R") => "resistance",
        ("CircuitForge:Capacitor" | "CircuitForge:Polarized_Capacitor", _) | (_, "C") => {
            "capacitance"
        }
        ("CircuitForge:Inductor", _) | (_, "L") => "inductance",
        ("CircuitForge:Crystal", _) | (_, "Crystal") => "frequency",
        ("CircuitForge:Battery", _) | (_, "Battery") => "voltage",
        ("CircuitForge:Fuse", _) | (_, "Fuse") => "current",
        _ => "text",
    }
}
pub(super) fn prefix(s: &str) -> &str {
    s.trim_end_matches(|c: char| c == '?' || c.is_ascii_digit())
}
pub(super) fn group(n: &Node) -> Option<usize> {
    let mut parts = n.arg(1).rsplit('_');
    if parts.next()? == "2" {
        return None;
    }
    parts.next()?.parse().ok()
}
type Symbols<'a> = HashMap<&'a str, &'a Node<'a>>;
fn symbols<'a>(n: &'a Node<'a>) -> Result<Symbols<'a>> {
    ensure!(
        n.tag() == "kicad_symbol_lib",
        "expected KiCad symbol library"
    );
    let mut map = Symbols::new();
    for s in n.all("symbol") {
        ensure!(
            map.insert(s.arg(1), s).is_none(),
            "duplicate symbol {}",
            s.arg(1)
        )
    }
    Ok(map)
}
fn chain<'a>(map: &Symbols<'a>, name: &str) -> Result<Vec<&'a Node<'a>>> {
    let mut out = vec![];
    let mut name = name;
    while !name.is_empty() {
        ensure!(out.len() < 32, "cyclic or deep symbol inheritance");
        let n = *map
            .get(name)
            .with_context(|| format!("missing symbol {name}"))?;
        out.push(n);
        name = n.field("extends");
    }
    ensure!(!out.is_empty(), "empty symbol");
    Ok(out)
}
fn decoded(n: &Node, i: usize) -> String {
    n.kids
        .get(i)
        .and_then(|v| serde_json::from_str(v.s).ok())
        .unwrap_or_else(|| n.arg(i).to_owned())
}
pub fn scan(library: &str, src: &str) -> Result<Vec<Entry>> {
    let n = root(src)?;
    let map = symbols(&n)?;
    let mut result = Vec::new();
    for s in n.all("symbol") {
        let name = s.arg(1);
        let nodes = chain(&map, name)?;
        let prop = |key: &str| {
            nodes
                .iter()
                .flat_map(|s| s.all("property"))
                .find(|p| p.arg(1) == key)
                .map(|p| decoded(p, 2))
                .unwrap_or_default()
        };
        let mut pin_count = 0;
        let mut units = 1;
        for sub in nodes.iter().flat_map(|s| s.all("symbol")) {
            if let Some(u) = group(sub) {
                units = units.max(u);
                pin_count += sub.all("pin").count()
            }
        }
        let lib = format!("{library}:{name}");
        result.push(Entry {
            kind: kind(&lib).into(),
            lib,
            description: prop("Description"),
            keywords: prop("ki_keywords"),
            footprint: prop("Footprint"),
            ki_fp_filters: prop("ki_fp_filters"),
            prefix: prefix(&prop("Reference")).into(),
            value: prop("Value"),
            pin_count,
            units,
            power: nodes.iter().any(|n| n.all("power").next().is_some()),
        });
    }
    Ok(result)
}
/// Flatten derived properties and rename the base's nested unit identifiers.
pub fn resolve(id: &str, src: &str) -> Result<String> {
    let n = root(src)?;
    flatten(id, src, &symbols(&n)?)
}
pub fn resolve_many<'a>(
    ids: impl IntoIterator<Item = &'a str>,
    src: &str,
) -> Result<std::collections::BTreeMap<String, String>> {
    let n = root(src)?;
    let map = symbols(&n)?;
    ids.into_iter()
        .map(|id| Ok((id.to_owned(), flatten(id, src, &map)?)))
        .collect()
}
fn flatten(id: &str, src: &str, map: &Symbols<'_>) -> Result<String> {
    let (_, name) = id.split_once(':').context("expected library:symbol")?;
    let nodes = chain(map, name)?;
    let mut seen = HashSet::new();
    let mut out = format!("(symbol {}", serde_json::to_string(id)?);
    for node in nodes {
        for item in node.kids.iter().skip(2) {
            let tag = item.tag();
            if tag == "extends" {
                continue;
            }
            if tag == "symbol" {
                let tail = item
                    .arg(1)
                    .strip_prefix(node.arg(1))
                    .context("invalid symbol unit name")?;
                let sub = serde_json::to_string(&format!("{name}{tail}"))?;
                out.push_str(&format!(
                    "\n(symbol {sub}{}",
                    &src[item.kids[1].r.end..item.r.end]
                ));
            } else if seen.insert((tag, if tag == "property" { item.arg(1) } else { "" })) {
                out.push('\n');
                out.push_str(item.s);
            }
        }
    }
    out.push(')');
    Ok(out)
}
pub fn detail(text: &str) -> Result<Value> {
    let n = root(text)?;
    ensure!(n.tag() == "symbol", "invalid symbol");
    Ok(schematic::definition(&n))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn derived_units() {
        let src = r#"(kicad_symbol_lib (symbol "Child" (extends "Base")(property "Value" "Child"))
 (symbol "Base" (property "Reference" "U")(property "Description" "dual amplifier")
 (symbol "Base_1_1" (pin input line (name "IN")(number "1")(alternate "CLK" input clock)))
 (symbol "Base_2_1" (pin output line (name "OUT")(number "2")))))"#;
        let list = scan("Demo", src).unwrap();
        assert_eq!(list[0].units, 2);
        assert_eq!(list[0].pin_count, 2);
        assert_eq!(list[0].description, "dual amplifier");
        let text = resolve("Demo:Child", src).unwrap();
        assert!(!text.contains("extends") && text.contains("Child_2_1"));
        let def = detail(&text).unwrap();
        assert_eq!(def["pins"][0]["alternates"][0]["name"], "CLK");
        assert!(resolve("Demo:Missing", src).is_err());
        assert!(scan("Bad", r#"(kicad_symbol_lib(symbol "X"(extends "X")))"#).is_err());
    }
}
