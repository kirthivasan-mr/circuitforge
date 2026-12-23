//! Advisory direction check for simple battery circuits. Never infer voltage
//! from net labels, reference prefixes or the orientation on the page.
use super::*;
use std::collections::{HashMap, HashSet};

impl Netlist {
    pub fn polarity(&self) -> Vec<Value> {
        let mut pins = HashMap::new();
        let mut functions: HashMap<&str, Vec<(&str, usize)>> = HashMap::new();
        for (i, net) in self.signals.iter().enumerate() {
            for p in &net.pins {
                functions
                    .entry(&p.reference)
                    .or_default()
                    .push((&p.function, i));
                if pins
                    .insert((p.reference.as_str(), p.number.as_str()), i)
                    .is_some()
                {
                    return vec![]; // ambiguous netlist
                }
            }
        }
        let pair = |c: &Component| -> Option<(usize, usize)> {
            let r = c.reference.as_str();
            let a = *pins.get(&(r, "1"))?;
            let b = *pins.get(&(r, "2"))?;
            (a != b).then_some((a, b))
        };
        // Use explicit terminal names, never a guessed pin order for installed parts.
        let named = |c: &Component, positive: &str, negative: &str| -> Option<(usize, usize)> {
            let terminals = functions.get(c.reference.as_str())?;
            if terminals.len() != 2 {
                return None;
            }
            let find = |name: &str| {
                terminals
                    .iter()
                    .find(|p| p.0.eq_ignore_ascii_case(name))
                    .map(|p| p.1)
            };
            let a = find(positive)?;
            let b = find(negative)?;
            (a != b).then_some((a, b))
        };
        let mut edges: HashMap<usize, Vec<usize>> = HashMap::new();
        for c in &self.components {
            if matches!(
                c.library.as_str(),
                "CircuitForge:Resistor"
                    | "CircuitForge:Fuse"
                    | "Device:R"
                    | "Device:R_Small"
                    | "Device:R_US"
                    | "Device:Fuse"
                    | "Device:Fuse_Small"
            ) && let Some((a, b)) = pair(c)
            {
                edges.entry(a).or_default().push(b);
                edges.entry(b).or_default().push(a);
            }
        }
        let reachable = |start: usize, stop: usize| {
            let mut seen = HashSet::new();
            let mut stack = vec![start];
            while let Some(i) = stack.pop() {
                if i != stop
                    && seen.insert(i)
                    && let Some(next) = edges.get(&i)
                {
                    stack.extend(next);
                }
            }
            seen
        };
        let mut warnings = vec![];
        for battery in self.components.iter().filter(|c| {
            matches!(
                c.library.as_str(),
                "CircuitForge:Battery" | "Device:Battery" | "Device:Battery_Cell"
            )
        }) {
            let Some((plus, minus)) = named(battery, "+", "-").or_else(|| pair(battery)) else {
                continue;
            };
            let high = reachable(plus, minus);
            let low = reachable(minus, plus);
            for c in &self.components {
                if c.reference == battery.reference {
                    continue;
                }
                let orientation = named(c, "A", "K")
                    .or_else(|| named(c, "Anode", "Cathode"))
                    .map(|(a, k)| (a, k, "K"))
                    .or_else(|| named(c, "+", "-").map(|(p, n)| (p, n, "-")))
                    .or_else(|| match c.library.as_str() {
                        "CircuitForge:LED" | "CircuitForge:Diode" => {
                            pair(c).map(|(a, b)| (b, a, "K"))
                        }
                        "CircuitForge:Polarized_Capacitor"
                        | "Device:C_Polarized"
                        | "Device:C_Polarized_Small" => pair(c).map(|(a, b)| (a, b, "-")),
                        _ => None,
                    });
                let Some((positive, negative, label)) = orientation else {
                    continue;
                };
                if high.contains(&negative)
                    && !low.contains(&negative)
                    && low.contains(&positive)
                    && !high.contains(&positive)
                {
                    warnings.push(json!({"type":"reversed_polarity","severity":"warning",
                        "reference":c.reference,"battery":battery.reference,
                        "description":format!("{} may be reversed. Its {} terminal connects toward {} +, directly or through resistors or fuses.", c.reference,label,battery.reference)}));
                }
            }
        }
        warnings
    }
}
