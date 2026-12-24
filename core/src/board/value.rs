use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub type Properties = BTreeMap<String, String>;
pub const FIELDS: [&str; 9] = [
    "Voltage",
    "Tolerance",
    "Dielectric",
    "Power",
    "Current",
    "Temperature",
    "Manufacturer",
    "MPN",
    "Datasheet",
];
const SCALE: [(&str, f64); 9] = [
    ("p", 1e-12),
    ("n", 1e-9),
    ("u", 1e-6),
    ("m", 1e-3),
    ("", 1.),
    ("k", 1e3),
    ("M", 1e6),
    ("G", 1e9),
    ("T", 1e12),
];
fn kind(lib: &str) -> (&'static str, &'static str) {
    match super::catalog::kind(lib) {
        "resistance" => ("\u{03a9}", "4k7"),
        "capacitance" => ("F", "100nF"),
        "inductance" => ("H", "10uH"),
        "frequency" => ("Hz", "16MHz"),
        "voltage" => ("V", "3V"),
        "current" => ("A", "500mA"),
        _ => ("", "a part name"),
    }
}
fn prefixes(unit: &str) -> impl DoubleEndedIterator<Item = (&'static str, f64)> + '_ {
    SCALE.into_iter().filter(move |(_, s)| match unit {
        "F" => *s <= 1.,
        "Ω" => *s >= 1e-6,
        "Hz" => *s >= 1e-3,
        _ => true,
    })
}
pub(super) fn parse(raw: &str, unit: &str) -> Option<f64> {
    let s = raw
        .trim()
        .replace(['µ', 'μ'], "u")
        .replace("Ohm", "Ω")
        .replace("ohm", "Ω");
    let s = s.strip_suffix(unit).unwrap_or(&s).trim_end();
    if let Ok(n) = s.parse::<f64>() {
        return Some(n);
    }
    for (p, f) in prefixes(unit).chain([("R", 1.), ("K", 1e3)]) {
        if p.is_empty() || (matches!(p, "R" | "K") && unit != "Ω") {
            continue;
        }
        if let Some((l, r)) = s.split_once(p) {
            if r.is_empty() {
                return Some(l.trim_end().parse::<f64>().ok()? * f);
            }
            if unit == "Ω" && l.bytes().chain(r.bytes()).all(|b| b.is_ascii_digit()) {
                return Some(format!("{l}.{r}").parse::<f64>().ok()? * f);
            }
        }
    }
    None
}
fn format_si(si: f64, unit: &str) -> Result<String> {
    ensure!(
        si.is_finite() && (0.0..1e18).contains(&si),
        "expected a finite non-negative value below 1e18"
    );
    let (p, f) = prefixes(unit)
        .rev()
        .find(|(_, s)| si >= *s * (1. - 1e-13))
        .unwrap_or(("", 1.));
    let number = format!("{:.12e}", si / f).parse::<f64>()?;
    ensure!(si == 0. || si >= 1e-18, "value too small");
    let suffix = if matches!(unit, "F" | "Ω") { "" } else { unit };
    Ok(format!("{number}{p}{suffix}"))
}
pub fn normalize(
    lib: &str,
    raw: Option<&str>,
    si: Option<f64>,
    unit: Option<&str>,
) -> Result<(String, Option<f64>)> {
    let (u, example) = kind(lib);
    let invalid = || {
        anyhow::anyhow!(
            "invalid value for {lib}, try {example} as text in value or a non-negative number in value_si with unit {u} (e.g. value_si=0.000001, unit={u}). Use one form only"
        )
    };
    if u.is_empty() {
        ensure!(si.is_none() && unit.is_none(), "expected a part name");
        let name = raw.unwrap_or("").trim();
        ensure!(!name.is_empty(), "enter a part name");
        return Ok((name.into(), None));
    }
    let n = match (raw, si, unit) {
        (Some(s), None, None) => parse(s, u).ok_or_else(invalid)?,
        (None, Some(n), Some(label)) if label == u || (u == "Ω" && label == "ohm") => n,
        _ => return Err(invalid()),
    };
    let text = format_si(n, u).map_err(|_| invalid())?;
    let normalized = parse(&text, u);
    Ok((text, normalized))
}
pub fn properties(input: &Properties) -> Result<Properties> {
    let mut out = Properties::new();
    for (key, val) in input {
        let v = val.trim();
        ensure!(
            FIELDS.contains(&key.as_str())
                && !v.is_empty()
                && v.len() <= 256
                && !v.chars().any(char::is_control),
            "invalid property {key}"
        );
        let text = match key.as_str() {
            "Voltage" | "Power" | "Current" => {
                let u = match key.as_str() {
                    "Voltage" => "V",
                    "Power" => "W",
                    _ => "A",
                };
                let n = parse(v, u)
                    .filter(|x| *x > 0.)
                    .ok_or_else(|| anyhow::anyhow!("{key} needs a positive rating in {u}"))?;
                format_si(n, u)?
            }
            "Tolerance" => {
                let t = v.strip_suffix('%').unwrap_or(v).trim().parse::<f64>()?;
                ensure!(t > 0. && t <= 100., "expected tolerance up to 100%");
                format!("{t}%")
            }
            "Dielectric" => {
                let code = v.to_uppercase();
                ensure!(
                    matches!(
                        code.as_str(),
                        "C0G" | "NP0" | "X7R" | "X5R" | "X7S" | "X6S" | "X8R" | "Y5V" | "Z5U"
                    ),
                    "unknown dielectric, try X7R"
                );
                code
            }
            "Temperature" => {
                let Some((a, b)) = v.trim_end_matches("°C").trim().split_once("..") else {
                    bail!("use -40..85 °C")
                };
                let (a, b) = (a.trim().parse::<i32>()?, b.trim().parse::<i32>()?);
                ensure!(a >= -273 && a <= b, "invalid temperature range");
                format!("{a}..{b} °C")
            }
            "Datasheet" => {
                ensure!(
                    v.split_once("://").is_some_and(|(scheme, path)| matches!(
                        scheme,
                        "http" | "https"
                    ) && !path.is_empty()
                        && !path.starts_with('/'))
                        && !v.contains(char::is_whitespace),
                    "expected an HTTP(S) datasheet URL"
                );
                v.into()
            }
            _ => v.into(),
        };
        out.insert(key.clone(), text);
    }
    Ok(out)
}
pub fn preview(v: &Value) -> Result<Value> {
    let lib = v["lib"].as_str().unwrap_or_default();
    let (unit, _) = kind(lib);
    let units: Vec<_> = prefixes(unit)
        .filter(|_| !unit.is_empty())
        .map(|(p, _)| format!("{p}{unit}"))
        .collect();
    let input = v["value"].as_str().unwrap_or_default();
    let suffix = v["suffix"].as_str().unwrap_or_default();
    let mut result = json!({"units":units,"fields":FIELDS});
    let check = || -> Result<Value> {
        ensure!(
            suffix.is_empty()
                || units.iter().any(|s| s == suffix) && input.trim().parse::<f64>().is_ok(),
            "enter a number or choose Auto"
        );
        let (value, si) = normalize(lib, Some(&format!("{input}{suffix}")), None, None)?;
        let props = properties(&serde_json::from_value(
            v.get("properties").cloned().unwrap_or(json!({})),
        )?)?;
        Ok(json!({"value":value,"value_si":si,"unit":unit,"properties":props}))
    };
    match check() {
        Ok(data) => result["data"] = data,
        Err(e) => result["issue"] = json!(e.to_string()),
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dimensions_and_ratings() {
        for (lib, raw, text) in [
            ("Device:Crystal", "16000kHz", "16MHz"),
            ("Device:Fuse", "0.5A", "500mA"),
            ("Device:Battery", "3000mV", "3V"),
            ("Battery_Management:BQ24074RGT", "BQ24074RGT", "BQ24074RGT"),
            ("Device:L", "1e-5H", "10uH"),
        ] {
            assert_eq!(normalize(lib, Some(raw), None, None).unwrap().0, text);
        }
        assert_eq!(
            normalize("Device:C", None, Some(1e-7), Some("F"))
                .unwrap()
                .0,
            "100n"
        );
        assert!(normalize("Device:C", None, Some(1e-7), Some("nF")).is_err());
        assert!(normalize("Device:R", Some("1k"), Some(1e3), Some("ohm")).is_err());
        let props =
            |k: &str, v: &str| properties(&Properties::from([(k.to_owned(), v.to_owned())]));
        assert_eq!(props("Power", "0.25W").unwrap()["Power"], "250mW");
        assert_eq!(props("Dielectric", "x7r").unwrap()["Dielectric"], "X7R");
        for (k, v) in [
            ("Tolerance", "1%%"),
            ("Temperature", "85..-40"),
            ("Current", "10V"),
            ("Datasheet", "file:///test"),
            ("Voltage", "0V"),
            ("MPN", ""),
        ] {
            assert!(props(k, v).is_err())
        }
    }
    #[test]
    fn variants() {
        for s in [
            "100n",
            "100nF",
            "0.1uF",
            "0.1 µF",
            "1e-7F",
            "99.99999999999999n",
        ] {
            let (text, n) = normalize("Device:C", Some(s), None, None).unwrap();
            assert_eq!(text, "100n");
            assert!((n.unwrap() - 1e-7).abs() < 1e-20);
        }
        for (s, t) in [("4k7", "4.7k"), ("R47", "470m"), ("0R", "0"), ("1MΩ", "1M")] {
            let result = normalize("Device:R", Some(s), None, None).unwrap();
            assert_eq!(result.0, t);
            assert_eq!(normalize("Device:R", Some(t), None, None).unwrap(), result);
        }
        for s in ["10uF", "-1", "", "NaN", "1x", "1kV", "inf"] {
            assert!(normalize("Device:R", Some(s), None, None).is_err())
        }
    }
}
