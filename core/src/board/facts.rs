//! What the datasheets say, stated by the designer with the page it comes from,
//! and compared with the schematic.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Facts {
    /// Link or file of the datasheet, with the pages that were used.
    pub source: String,
    /// Lowest and highest supply voltage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supply_v: Option<[f64; 2]>,
    /// What each pin needs.
    #[serde(default)]
    pub pins: Vec<Need>,
}
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Need {
    /// Pin number, or a name for every pin of that name.
    pub pin: String,
    /// The net it goes to, such as GND or +3V3. "open" for a pin left alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// The part between the pin and that net. Without it they are joined directly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Kind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// How many of these parts.
    #[serde(default = "one")]
    pub count: usize,
}
fn one() -> usize {
    1
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Capacitor,
    Resistor,
    Inductor,
    Crystal,
    Diode,
}
impl Kind {
    fn fits(self, reference: &str) -> bool {
        let prefix = reference.trim_end_matches(|c: char| c.is_ascii_digit());
        match self {
            Self::Capacitor => prefix == "C",
            Self::Resistor => prefix == "R",
            Self::Inductor => matches!(prefix, "L" | "FB"),
            Self::Crystal => matches!(prefix, "Y" | "X"),
            Self::Diode => prefix == "D",
        }
    }
    fn unit(self) -> &'static str {
        match self {
            Self::Capacitor => "F",
            Self::Resistor => "\u{03a9}",
            Self::Inductor => "H",
            Self::Crystal => "Hz",
            Self::Diode => "V",
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Capacitor => "capacitor",
            Self::Resistor => "resistor",
            Self::Inductor => "inductor",
            Self::Crystal => "crystal",
            Self::Diode => "diode",
        }
    }
}
/// Parts whose datasheet decides how they are connected.
pub fn needs_datasheet(reference: &str) -> bool {
    matches!(
        reference.trim_end_matches(|c: char| c.is_ascii_digit()),
        "U" | "IC" | "Q"
    )
}
impl Facts {
    pub fn check(&self, reference: &str) -> Result<()> {
        ensure!(
            (4..=400).contains(&self.source.trim().len()),
            "{reference}: source needs the link or file of the datasheet and the pages you used"
        );
        ensure!(
            self.supply_v
                .is_none_or(|[lo, hi]| lo <= hi && lo.abs() <= 1000. && hi.abs() <= 1000.),
            "{reference}: supply_v needs the lowest and the highest voltage"
        );
        ensure!(self.pins.len() <= 400, "{reference}: too many pins");
        for p in &self.pins {
            ensure!(
                p.to.is_some() || p.part.is_some(),
                "{reference}.{} needs to or part, such as {{\"pin\":\"VCAP\",\"part\":\"capacitor\",\"value\":\"2.2uF\",\"to\":\"GND\"}}",
                p.pin
            );
            if let (Some(kind), Some(v)) = (p.part, &p.value) {
                ensure!(
                    value::parse(v, kind.unit()).is_some_and(|v| v > 0.),
                    "{reference}.{}: cannot read the value {v}",
                    p.pin
                );
            }
        }
        Ok(())
    }
}
fn same_net(net: &str, want: &str) -> bool {
    let last = |n: &str| {
        n.rsplit('/')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase()
    };
    last(net) == last(want) || matches!(last(want).as_str(), "GND" | "VSS") && review::ground(net)
}

/// Where the schematic differs from the stated facts, and which parts have none.
pub fn datasheet_review(
    netlist: &Netlist,
    facts: &BTreeMap<String, Facts>,
    loads: &Loads,
) -> Value {
    let mut findings = vec![];
    let values: BTreeMap<&str, &str> = netlist
        .components
        .iter()
        .map(|c| (c.reference.as_str(), c.value.as_str()))
        .collect();
    for (r, f) in facts
        .iter()
        .filter(|(r, _)| values.contains_key(r.as_str()))
    {
        // Every pin of the part with its net.
        let pins: Vec<(&Pin, &Signal)> = netlist
            .signals
            .iter()
            .flat_map(|s| {
                s.pins
                    .iter()
                    .filter(|p| p.reference == *r)
                    .map(move |p| (p, s))
            })
            .collect();
        let mut say = |pin: &str, message: String| {
            findings.push(json!({"kind":"datasheet","reference":r,"pin":pin,"source":f.source,"message":message}));
        };
        for need in &f.pins {
            let named = |by_number: bool| -> Vec<_> {
                pins.iter()
                    .filter(|(p, _)| {
                        if by_number {
                            p.number == need.pin
                        } else {
                            p.function == need.pin
                                || p.function.starts_with(&format!("{}_", need.pin))
                        }
                    })
                    .collect()
            };
            let mut found = named(true);
            if found.is_empty() {
                found = named(false);
            }
            if found.is_empty() {
                say(
                    &need.pin,
                    format!(
                        "{r} has no pin {}. Check the datasheet's pin table against the symbol",
                        need.pin
                    ),
                );
                continue;
            }
            let mut seen = BTreeSet::new();
            for (p, net) in found {
                let pin = format!("{r}.{}", p.number);
                if need.to.as_deref() == Some("open") {
                    if net.pins.len() > 1 {
                        say(
                            &p.number,
                            format!("{pin} must stay open, but it is connected to {}", net.name),
                        );
                    }
                    continue;
                }
                let Some(kind) = need.part else {
                    let want = need.to.as_deref().unwrap_or_default();
                    if !same_net(&net.name, want) {
                        say(
                            &p.number,
                            format!("{pin} must be on {want}, but it is on {}", net.name),
                        );
                    }
                    continue;
                };
                // Pins on one net share its parts.
                if !seen.insert(&net.name) {
                    continue;
                }
                let want = need
                    .value
                    .as_deref()
                    .and_then(|v| value::parse(v, kind.unit()));
                let count = net
                    .pins
                    .iter()
                    .filter(|q| q.reference != *r && kind.fits(&q.reference))
                    .filter(|q| {
                        need.to.as_deref().is_none_or(|to| {
                            netlist.signals.iter().any(|s| {
                                s.name != net.name
                                    && same_net(&s.name, to)
                                    && s.pins.iter().any(|k| k.reference == q.reference)
                            })
                        })
                    })
                    .filter(|q| {
                        want.is_none_or(|w| {
                            value::parse(
                                values.get(q.reference.as_str()).unwrap_or(&""),
                                kind.unit(),
                            )
                            .is_some_and(|v| (0.79 * w..=1.26 * w).contains(&v))
                        })
                    })
                    .map(|q| q.reference.as_str())
                    .collect::<BTreeSet<_>>()
                    .len();
                if count < need.count {
                    let value = need
                        .value
                        .as_deref()
                        .map_or(String::new(), |v| format!("{v} "));
                    let to = need
                        .to
                        .as_deref()
                        .map_or(String::new(), |t| format!(" to {t}"));
                    say(
                        &p.number,
                        format!(
                            "{pin} needs {} {value}{}{to}, found {count}",
                            need.count,
                            kind.name()
                        ),
                    );
                }
            }
        }
        if let Some([lo, hi]) = f.supply_v {
            let mut seen = BTreeSet::new();
            for (p, net) in &pins {
                let volts = loads
                    .voltages_v
                    .get(&net.name)
                    .copied()
                    .or_else(|| ipc::named_voltage(&net.name));
                if let Some(v) = volts.filter(|_| {
                    p.electrical_type.starts_with("power_in") && !review::ground(&net.name)
                }) && !(lo..=hi).contains(&v)
                    && seen.insert(&net.name)
                {
                    say(
                        &p.number,
                        format!(
                            "{r}.{} is on {} with {v} V, outside its supply range of {lo} to {hi} V",
                            p.number, net.name
                        ),
                    );
                }
            }
        }
    }
    let missing: BTreeSet<&str> = values
        .keys()
        .copied()
        .filter(|r| needs_datasheet(r) && !facts.contains_key(*r))
        .collect();
    json!({"findings":findings,"missing":missing,"stated":facts.keys().filter(|r| values.contains_key(r.as_str())).collect::<Vec<_>>()})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_pins_parts_and_supply() -> Result<()> {
        let net = |name: &str, pins: &str| {
            let nodes: String = pins
                .split(' ')
                .map(|p| {
                    let (r, n) = p.split_once('.').unwrap();
                    let (kind, name) = match (r, n) {
                        ("U1", "1" | "2") => ("power_in", "VDD"),
                        ("U1", "3") => ("passive", "VCAP"),
                        _ => ("passive", "~"),
                    };
                    format!(
                        r#"(node (ref "{r}")(pin "{n}")(pinfunction "{name}")(pintype "{kind}"))"#
                    )
                })
                .collect();
            format!(r#"(net (name "{name}"){nodes})"#)
        };
        let comp = |r: &str, v: &str| format!(r#"(comp (ref "{r}")(value "{v}"))"#);
        let list = |cap: &str, nets: String| {
            let comps: String = [("U1", "MCU"), ("U2", "LDO"), ("C1", "100nF"), ("C2", cap)]
                .iter()
                .map(|(r, v)| comp(r, v))
                .collect();
            resolved(&format!(
                "(export (version E)(design (sheet (name /)))(components {comps})(nets {nets}))"
            ))
        };
        let nets = net("+3V3", "U1.1 U1.2 C1.1")
            + &net("GND", "C1.2 C2.2 U1.5")
            + &net("CAP", "U1.3 C2.1")
            + &net("NC", "U1.6");
        let facts: BTreeMap<String, Facts> = serde_json::from_value(
            json!({"U1":{"source":"https://example.com/mcu.pdf p. 20","supply_v":[1.7,3.6],"pins":[
            {"pin":"VDD","part":"capacitor","value":"100nF","to":"GND"},
            {"pin":"VCAP","part":"capacitor","value":"2.2uF","to":"GND"},
            {"pin":"5","to":"VSS"},{"pin":"6","to":"open"}]}}),
        )?;
        facts["U1"].check("U1")?;
        let good = datasheet_review(&list("2.2uF", nets.clone())?, &facts, &Loads::default());
        assert_eq!(
            (&good["findings"], &good["missing"]),
            (&json!([]), &json!(["U2"])),
            "{good}"
        );
        let wrong = datasheet_review(
            &list(
                "100nF",
                nets.replace("+3V3", "+5V").replace(
                    "(name \"NC\")",
                    "(name \"NC\")(node (ref \"C1\")(pin \"9\"))",
                ),
            )?,
            &facts,
            &Loads::default(),
        );
        let said: Vec<_> = wrong["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["message"].as_str().unwrap())
            .collect();
        assert_eq!(said.len(), 3, "{said:?}");
        assert!(
            said[0].contains("needs 1 2.2uF capacitor to GND")
                && said[1].contains("must stay open")
                && said[2].contains("5 V")
        );
        assert!(
            serde_json::from_value::<Facts>(json!({"source":""}))?
                .check("U1")
                .is_err()
        );
        Ok(())
    }
}
