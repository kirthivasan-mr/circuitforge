//! KiCad net classes from the project file. A net takes its class from an
//! explicit `netclass_assignments` entry, else the first matching
//! `netclass_patterns` wildcard, else Default. Missing class fields inherit
//! the Default class, as KiCad does.
use super::*;
use crate::board::specctra::Class;

/// Case-sensitive wildcard match with `*` and `?`, as KiCad patterns use.
pub(crate) fn glob(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut i, mut j, mut star, mut mark) = (0, 0, None, 0);
    while j < t.len() {
        if i < p.len() && (p[i] == '?' || p[i] == t[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(s) = star {
            i = s + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|&c| c == '*')
}

pub(crate) fn resolve(
    settings: &Value,
    width_nm: Option<i64>,
    nets: &[&str],
) -> Result<(Vec<Class>, BTreeMap<String, usize>)> {
    let rules = &settings["board"]["design_settings"]["rules"];
    let ns = &settings["net_settings"];
    let list = ns["classes"].as_array().cloned().unwrap_or_default();
    ensure!(list.len() <= 32, "too many net classes");
    let val = |v: &Value| -> Result<Option<i64>> {
        if v.is_null() {
            Ok(None)
        } else {
            Ok(Some(nm(&v.to_string())?))
        }
    };
    let min_clear = val(&rules["min_clearance"])?.unwrap_or(0);
    let min_width = val(&rules["min_track_width"])?.unwrap_or(200_000);
    let default = list
        .iter()
        .position(|c| c["name"] == "Default")
        .unwrap_or(0);
    let base = list.get(default).cloned().unwrap_or(Value::Null);
    let field = |c: &Value, key: &str, fallback: i64| -> Result<i64> {
        Ok(val(&c[key])?.or(val(&base[key])?).unwrap_or(fallback))
    };
    let mut order = vec![default];
    order.extend((0..list.len()).filter(|&i| i != default));
    let mut classes = vec![];
    for &i in order.iter().take(list.len().max(1)) {
        let c = list.get(i).cloned().unwrap_or(Value::Null);
        let name = c["name"].as_str().unwrap_or("Default").to_owned();
        let mut width = field(&c, "track_width", 250_000)?;
        if classes.is_empty()
            && let Some(w) = width_nm
        {
            width = w
        }
        let class = Class {
            clearance: field(&c, "clearance", 200_000)?.max(min_clear),
            via: field(&c, "via_diameter", 600_000)?,
            drill: field(&c, "via_drill", 300_000)?,
            width,
            name,
        };
        ensure!(
            (50_000..=5_000_000).contains(&class.width)
                && class.width >= min_width
                && (10_000..=5_000_000).contains(&class.clearance)
                && (10_000..class.via).contains(&class.drill)
                && class.via <= 10_000_000
                && class.width <= class.via,
            "invalid routing dimensions in net class {}",
            class.name
        );
        classes.push(class);
    }
    let index = |name: &str| classes.iter().position(|c| c.name == name);
    let mut class_of = BTreeMap::new();
    let patterns = ns["netclass_patterns"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    ensure!(patterns.len() <= 1024, "too many net class patterns");
    for &net in nets {
        // KiCad 9 assignments map a net to one class name or a list of names.
        let explicit = &ns["netclass_assignments"][net];
        let assigned = explicit.as_str().or_else(|| {
            explicit
                .as_array()
                .and_then(|v| v.first())
                .and_then(Value::as_str)
        });
        let by_pattern = || {
            patterns.iter().find_map(|p| {
                let pat = p["pattern"].as_str()?;
                glob(pat, net).then(|| p["netclass"].as_str()).flatten()
            })
        };
        if let Some(name) = assigned.or_else(by_pattern) {
            let i = index(name).with_context(|| format!("unknown net class {name}"))?;
            if i != 0 {
                class_of.insert(net.to_owned(), i);
            }
        }
    }
    Ok((classes, class_of))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wildcard_and_inheritance() {
        assert!(glob("/SW_*", "/SW_L1") && glob("+3V?", "+3V3") && glob("*", ""));
        assert!(!glob("/SW_*", "/SD_CLK") && !glob("GND", "AGND"));
        let s = json!({"net_settings":{"classes":[
            {"name":"Default","clearance":0.15,"track_width":0.25,"via_diameter":0.5,"via_drill":0.25},
            {"name":"Power","track_width":0.5,"clearance":0.2,"via_diameter":0.8,"via_drill":0.4}],
            "netclass_patterns":[{"netclass":"Power","pattern":"/V*"}],
            "netclass_assignments":{"GND":["Power"]}}});
        let (c, of) = resolve(&s, None, &["/VSYS", "GND", "/SDA"]).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(of.get("/VSYS"), Some(&1));
        assert_eq!(of.get("GND"), Some(&1));
        assert!(!of.contains_key("/SDA"));
        let bad = json!({"net_settings":{"classes":[{"name":"Default"}],
            "netclass_patterns":[{"netclass":"Missing","pattern":"*"}]}});
        assert!(resolve(&bad, None, &["X"]).is_err());
    }
}
