//! The electrical type of pins, which ERC compares. A change is made in the copy
//! of the symbol that the sheet keeps, so it holds for this project only and for
//! every part on that sheet with the same symbol. Libraries stay as they are.
use super::*;
use std::collections::BTreeMap;

/// The types KiCad knows.
const PIN_TYPES: [&str; 12] = [
    "input",
    "output",
    "bidirectional",
    "tri_state",
    "passive",
    "free",
    "unspecified",
    "power_in",
    "power_out",
    "open_collector",
    "open_emitter",
    "no_connect",
];
/// `pin` is U1.5, or U1.VDD for all pins of that name.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PinType {
    pub pin: String,
    #[serde(rename = "type")]
    pub kind: String,
}

/// The copy of its library symbol that a placed symbol uses.
fn cached<'a, 'b>(n: &'a Node<'b>, symbol: &Node) -> Option<&'a Node<'b>> {
    let name = match symbol.field("lib_name") {
        "" => symbol.field("lib_id"),
        name => name,
    };
    n.all("lib_symbols")
        .flat_map(|d| d.all("symbol"))
        .find(|d| d.arg(1) == name)
}
pub(super) fn set_types(s: &str, list: &[PinType]) -> Result<String> {
    if list.is_empty() {
        return Ok(s.to_owned());
    }
    let n = root(s)?;
    let mut wanted: BTreeMap<usize, (Range<usize>, &str)> = BTreeMap::new();
    for t in list {
        ensure!(
            PIN_TYPES.contains(&t.kind.as_str()),
            "unknown pin type {}. Use one of: {}",
            t.kind,
            PIN_TYPES.join(", ")
        );
        let (part, pin) = t
            .pin
            .split_once('.')
            .filter(|(a, b)| !a.is_empty() && !b.is_empty())
            .with_context(|| format!("invalid pin {}: expected U1.5 or U1.VDD", t.pin))?;
        let symbol = n
            .all("symbol")
            .find(|v| prop(v, "Reference") == part)
            .with_context(|| format!("{part} is not on this sheet"))?;
        let def = cached(&n, symbol)
            .with_context(|| format!("the sheet has no symbol definition for {part}"))?;
        ensure!(
            def.all("power").next().is_none(),
            "{part} is a power symbol. Its pin type joins the net and cannot be changed"
        );
        let pins: Vec<_> = def.all("symbol").flat_map(|u| u.all("pin")).collect();
        // A number is exact. A name can belong to several pins.
        let key = if pins.iter().any(|p| p.field("number") == pin) {
            "number"
        } else {
            "name"
        };
        let mut found = false;
        for p in pins.iter().filter(|p| p.field(key) == pin) {
            found = true;
            let word = p.kids.get(1).context("malformed pin")?;
            let (_, kind) = wanted
                .entry(word.r.start)
                .or_insert((word.r.clone(), &t.kind));
            ensure!(*kind == t.kind, "{} has two different types", t.pin);
        }
        ensure!(found, "{part} has no pin {pin}");
    }
    let patches = wanted
        .into_values()
        .map(|(r, kind)| (r, kind.to_owned()))
        .collect();
    let out = edit::apply(s, patches)?;
    root(&out)?;
    Ok(out)
}
/// Library names of the symbols that are placed on a sheet.
pub fn placed_symbols(s: &str) -> Result<std::collections::BTreeSet<String>> {
    Ok(root(s)?
        .all("symbol")
        .map(|v| v.field("lib_id").to_owned())
        .collect())
}
/// Pins whose type differs from the library, with the parts they belong to.
/// Symbols whose library is unknown are left out.
pub fn changed_types(s: &str, library: impl Fn(&str) -> Option<Value>) -> Result<Vec<Value>> {
    let n = root(s)?;
    let mut parts: BTreeMap<(&str, usize), HashSet<&str>> = BTreeMap::new();
    for v in n.all("symbol") {
        if let Some(def) = cached(&n, v) {
            parts
                .entry((v.field("lib_id"), def.r.start))
                .or_default()
                .insert(prop(v, "Reference"));
        }
    }
    let mut out = vec![];
    for ((lib, start), refs) in parts {
        let Some(master) = library(lib) else { continue };
        let Some(def) = n
            .all("lib_symbols")
            .flat_map(|d| d.all("symbol"))
            .find(|d| d.r.start == start)
        else {
            continue;
        };
        let mut refs: Vec<_> = refs.into_iter().collect();
        refs.sort_by_key(|r| (r.len(), *r));
        let mut seen = HashSet::new();
        for pin in neat::list(&definition(def)["pins"]) {
            let old = neat::list(&master["pins"])
                .iter()
                .find(|p| p["number"] == pin["number"] && p["unit"] == pin["unit"]);
            let Some(old) = old.filter(|p| p["electrical_type"] != pin["electrical_type"]) else {
                continue;
            };
            if seen.insert(pin["number"].to_string()) {
                out.push(
                    json!({"symbol":lib,"parts":refs,"pin":pin["number"],"name":pin["name"],
                    "type":pin["electrical_type"],"library_type":old["electrical_type"]}),
                );
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SHEET: &str = r##"(kicad_sch (version 20260306) (uuid "r") (lib_symbols
 (symbol "X:REG" (property "Reference" "U") (symbol "REG_0_1" (rectangle (start 0 0)(end 1 1)))
  (symbol "REG_1_1" (pin power_in line (at 0 0 0) (length 1) (name "VDD") (number "1"))
   (pin power_in line (at 0 2 0) (length 1) (name "VDD") (number "2"))
   (pin output line (at 0 4 0) (length 1) (name "OUT") (number "3") (alternate "IO" bidirectional line))))
 (symbol "power:GND" (power) (property "Reference" "#PWR") (symbol "GND_1_1" (pin power_in line (at 0 0 0) (length 0) (name "GND") (number "1")))))
 (symbol (lib_id "X:REG") (at 10 10 0) (unit 1) (uuid "a") (property "Reference" "U1"))
 (symbol (lib_id "X:REG") (at 30 10 0) (unit 1) (uuid "b") (property "Reference" "U10"))
 (symbol (lib_id "X:REG") (at 50 10 0) (unit 1) (uuid "d") (property "Reference" "U2"))
 (symbol (lib_id "power:GND") (at 10 20 0) (unit 1) (uuid "c") (property "Reference" "#PWR1")))"##;
    fn set(list: &[(&str, &str)]) -> Result<String> {
        let list: Vec<_> = list
            .iter()
            .map(|(pin, kind)| PinType {
                pin: pin.to_string(),
                kind: kind.to_string(),
            })
            .collect();
        set_types(SHEET, &list)
    }
    #[test]
    fn changes_only_the_type_and_reports_it() -> Result<()> {
        let s = set(&[("U1.3", "power_out")])?;
        assert_eq!(s, SHEET.replace("(pin output line", "(pin power_out line"));
        let library = |lib: &str| {
            (lib == "X:REG")
                .then(|| definition(root(SHEET).unwrap().kids[3].all("symbol").next().unwrap()))
        };
        assert_eq!(
            json!(changed_types(&s, library)?),
            json!([{"symbol":"X:REG","parts":["U1","U2","U10"],"pin":"3","name":"OUT","type":"power_out","library_type":"output"}])
        );
        assert!(changed_types(SHEET, library)?.is_empty());
        // A name takes all pins of that name.
        assert_eq!(
            set(&[("U2.VDD", "passive")])?
                .matches("(pin passive")
                .count(),
            2
        );
        Ok(())
    }
    #[test]
    fn refuses_what_cannot_be_right() {
        for (list, text) in [
            (vec![("U1.3", "strong")], "unknown pin type"),
            (vec![("U1.9", "input")], "no pin 9"),
            (vec![("U7.1", "input")], "not on this sheet"),
            (vec![("U1", "input")], "expected U1.5"),
            (vec![("#PWR1.1", "passive")], "power symbol"),
            (
                vec![("U1.3", "input"), ("U2.3", "passive")],
                "two different types",
            ),
        ] {
            let e = set(&list).unwrap_err().to_string();
            assert!(e.contains(text), "{e}");
        }
    }
}
