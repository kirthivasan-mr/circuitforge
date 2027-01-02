//! Voltages, currents and heat of a schematic at rest. This module knows which
//! parts can be calculated, writes the circuit for ngspice and judges its
//! answer. Every simplification is listed. A part without a dependable model
//! takes no current and is named, never guessed.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// What the schematic does not say.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Conditions {
    /// Supplies: voltage of a net to ground.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub net_v: BTreeMap<String, f64>,
    /// Pins that hold a voltage, such as an output that is high: `U1.3`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pin_v: BTreeMap<String, f64>,
    /// Current that a pin takes from its net, such as the supply of a chip.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pin_a: BTreeMap<String, f64>,
    /// Forward voltage of a diode or LED at 10 mA, from its datasheet.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub forward_v: BTreeMap<String, f64>,
    /// Switches and jumpers that are open. The others count as closed.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub open: BTreeSet<String>,
}
impl Conditions {
    fn check(&self) -> Result<()> {
        let all = [&self.net_v, &self.pin_v, &self.pin_a, &self.forward_v];
        ensure!(
            all.iter().map(|m| m.len()).sum::<usize>() + self.open.len() <= 500,
            "too many conditions"
        );
        for (k, v) in self.net_v.iter().chain(&self.pin_v) {
            ensure!(v.abs() <= 1000., "voltage of {k} must be -1000 to 1000 V");
        }
        for (k, v) in &self.pin_a {
            ensure!(v.abs() <= 100., "current of {k} must be -100 to 100 A");
        }
        for (k, v) in &self.forward_v {
            ensure!(
                (0.1..=20.).contains(v),
                "forward voltage of {k} must be 0.1 to 20 V"
            );
        }
        Ok(())
    }
}

/// Contacts, fuses and coils: small enough to ignore, large enough to solve.
const CONTACT: f64 = 0.01;
/// Current through a battery that no small battery gives.
const SHORT_A: f64 = 5.;
/// Usual limit of a small indicator LED without a stated rating.
const LED_A: f64 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Model {
    Resistor(f64),
    Capacitor,
    Contact(&'static str),
    Diode { forward: f64, n: f64, rs: f64 },
    Led { forward: f64 },
    Battery(f64),
    Bjt { npn: bool },
}
struct Part<'a> {
    c: &'a Component,
    model: Model,
    /// Nodes in the order of the model: plus and minus, or C, B and E.
    nodes: Vec<usize>,
}
/// A circuit that ngspice can calculate.
pub struct Circuit<'a> {
    parts: Vec<Part<'a>>,
    nets: Vec<&'a str>,
    /// Node of each net. 0 is ground.
    node: Vec<usize>,
    /// Ideal sources to ground: node, volts, what it is.
    sources: Vec<(usize, f64, String)>,
    /// Currents from a node to ground.
    loads: Vec<(usize, f64, String)>,
    /// Nets that a modelled part or source joins to ground.
    known: Vec<bool>,
    /// Parts without a model that may drive a node, by node.
    driven: Vec<BTreeSet<&'a str>>,
    assumed: Vec<String>,
    not_modelled: Vec<Value>,
    needs: Vec<String>,
}

fn prefix(reference: &str) -> &str {
    reference.trim_end_matches(|c: char| c.is_ascii_digit() || c == '?')
}
fn last(net: &str) -> &str {
    net.rsplit('/').next().unwrap_or(net)
}
/// A supply whose name is nothing but its voltage, such as +3V3 or 12V.
fn supply_by_name(net: &str) -> Option<f64> {
    let name = last(net);
    let plain = name
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'V' | 'v'));
    ipc::named_voltage(net).filter(|_| plain)
}
/// The current at which a diode has its forward voltage here.
const AT_A: f64 = 0.01;
fn saturation(forward: f64, n: f64, rs: f64) -> f64 {
    const VT: f64 = 0.025865;
    AT_A / ((forward - AT_A * rs) / (n * VT)).exp()
}
fn led_colour(text: &str) -> Option<f64> {
    let text = text.to_ascii_lowercase();
    [
        ("infrared", 1.2),
        ("blue", 3.),
        ("white", 3.),
        ("pure green", 3.),
        ("red", 1.9),
        ("orange", 2.),
        ("amber", 2.),
        ("yellow", 2.),
        ("green", 2.1),
    ]
    .into_iter()
    .find(|(name, _)| text.contains(name))
    .map(|(_, v)| v)
}

/// What a part is, and its pins in the order of the model. An error says why it
/// cannot be calculated. None is a part that carries no current of its own.
fn classify(
    c: &Component,
    pins: &[(&Pin, usize)],
    given: &Conditions,
    assumed: &mut Vec<String>,
) -> std::result::Result<Option<(Model, Vec<usize>)>, String> {
    let r = c.reference.as_str();
    let symbol = c.library.rsplit(':').next().unwrap_or_default();
    let text = format!("{symbol} {} {}", c.value, c.description).to_ascii_lowercase();
    let role = |p: &Pin| p.function.split('_').next().unwrap_or_default().to_owned();
    let by = |names: &[&str], number: &str| {
        pins.iter()
            .find(|(p, _)| names.contains(&role(p).as_str()))
            .or_else(|| pins.iter().find(|(p, _)| p.number == number))
            .map(|(_, net)| *net)
    };
    let two = || {
        let nets: Vec<usize> = pins.iter().map(|p| p.1).collect();
        (nets.len() == 2).then_some(nets)
    };
    let contact = |what| {
        two()
            .map(|nets| Some((Model::Contact(what), nets)))
            .ok_or_else(|| format!("a {what} with {} pins", pins.len()))
    };
    match prefix(r) {
        "TP" | "H" | "MH" | "FID" | "J" | "P" | "X" | "CN" | "ANT" | "LOGO" => Ok(None),
        "R" => {
            let nets = two().ok_or("a resistor with more than two pins")?;
            let ohm = value::parse(&c.value, "\u{03a9}")
                .filter(|v| *v >= 0.)
                .ok_or_else(|| format!("its value {} is not a resistance", c.value))?;
            Ok(Some((Model::Resistor(ohm.max(1e-3)), nets)))
        }
        "C" => {
            two().ok_or("a capacitor with more than two pins")?;
            let nets = [by(&["+"], "1"), by(&["-"], "2")];
            let nets = nets.into_iter().collect::<Option<Vec<_>>>();
            Ok(nets.map(|n| (Model::Capacitor, n)))
        }
        "L" | "FB" => contact("coil"),
        "F" => contact("fuse"),
        "NT" => contact("net tie"),
        "SW" | "S" | "JP" | "SJ" => {
            if given.open.contains(r) {
                return Ok(None);
            }
            if text.contains("jumper") && text.contains("open") {
                assumed.push(format!("{r} is a jumper that is open as made"));
                return Ok(None);
            }
            let found = contact("switch");
            if found.is_ok() {
                assumed.push(format!("{r} is closed"));
            }
            found
        }
        "BT" | "BAT" => {
            let volts = value::parse(&c.value, "V").filter(|v| *v > 0.);
            let volts = volts.ok_or_else(|| {
                format!(
                    "its value {} is no voltage. State the voltage of its net",
                    c.value
                )
            })?;
            let nets = [by(&["+"], "1"), by(&["-"], "2")];
            let nets = nets.into_iter().collect::<Option<Vec<_>>>();
            Ok(Some((Model::Battery(volts), nets.ok_or("its pins")?)))
        }
        "D" | "LED" => {
            if pins.len() != 2 {
                return Err(format!("a diode part with {} pins", pins.len()));
            }
            let nets = [by(&["A"], "2"), by(&["K"], "1")];
            let nets = nets.into_iter().collect::<Option<Vec<_>>>();
            let nets = nets.ok_or("its pins")?;
            let stated = given.forward_v.get(r).copied();
            let word = |w: &str| text.split(|c: char| !c.is_alphanumeric()).any(|t| t == w);
            if word("led") || text.contains("light emitting") || prefix(r) == "LED" {
                let forward = stated.or_else(|| led_colour(&text)).unwrap_or(2.);
                if stated.is_none() {
                    assumed.push(format!("{r} has {forward} V at 10 mA"));
                }
                return Ok(Some((Model::Led { forward }, nets)));
            }
            if ["zener", "tvs", "transient", "suppress", "varactor", "esd"]
                .iter()
                .any(|k| text.contains(k))
            {
                return Err("a Zener or protection diode".into());
            }
            let schottky = text.contains("schottky");
            let forward = stated.unwrap_or(if schottky { 0.3 } else { 0.7 });
            if stated.is_none() {
                assumed.push(format!("{r} has {forward} V at 10 mA"));
            }
            let (n, rs) = if schottky { (1.05, 0.1) } else { (1.75, 0.5) };
            Ok(Some((Model::Diode { forward, n, rs }, nets)))
        }
        "Q" => {
            let word = |w: &str| text.split(|c: char| !c.is_alphanumeric()).any(|t| t == w);
            let npn = word("npn");
            let roles: Option<Vec<usize>> = ["C", "B", "E"]
                .iter()
                .map(|k| pins.iter().find(|(p, _)| role(p) == *k).map(|p| p.1))
                .collect();
            match roles {
                Some(nets) if npn != word("pnp") => {
                    assumed.push(format!("{r} amplifies current 100 times"));
                    Ok(Some((Model::Bjt { npn }, nets)))
                }
                _ => Err("only NPN and PNP transistors with C, B and E pins".into()),
            }
        }
        _ => Err("no model for this kind of part".into()),
    }
}

/// Build the circuit of a resolved netlist.
pub fn circuit<'a>(list: &'a Netlist, given: &Conditions) -> Result<Circuit<'a>> {
    given.check()?;
    let nets: Vec<&str> = list.signals.iter().map(|s| s.name.as_str()).collect();
    let find = |name: &str| -> Result<usize> {
        if let Some(i) = nets.iter().position(|n| *n == name) {
            return Ok(i);
        }
        let mut short = (0..nets.len()).filter(|&i| last(nets[i]) == last(name));
        let found = short
            .next()
            .with_context(|| format!("unknown net {name}"))?;
        ensure!(short.next().is_none(), "ambiguous net {name}");
        Ok(found)
    };
    let pin = |name: &str| -> Result<usize> {
        let (r, p) = name
            .split_once('.')
            .with_context(|| format!("{name} needs a part and a pin, such as U1.3"))?;
        let at = |number: bool| -> BTreeSet<usize> {
            let fits = |q: &&Pin| {
                q.reference == r
                    && if number {
                        q.number == p
                    } else {
                        q.function == p || q.function.starts_with(&format!("{p}_"))
                    }
            };
            (0..nets.len())
                .filter(|&i| list.signals[i].pins.iter().any(|q| fits(&q)))
                .collect()
        };
        let mut found = at(true);
        if found.is_empty() {
            found = at(false);
        }
        ensure!(!found.is_empty(), "unknown pin {name}");
        ensure!(
            found.len() == 1,
            "{name} is on several nets, use the pin number"
        );
        Ok(*found.first().unwrap())
    };
    let known_part = |r: &String| list.components.iter().any(|c| c.reference == *r);
    for r in given.forward_v.keys().chain(&given.open) {
        ensure!(known_part(r), "unknown part {r}");
    }

    let mut assumed = vec![];
    let mut not_modelled = vec![];
    let mut needs = vec![];
    // Parts first, with nets in place of nodes.
    let mut parts = vec![];
    for c in &list.components {
        let mut pins: Vec<(&Pin, usize)> = vec![];
        for (i, s) in list.signals.iter().enumerate() {
            pins.extend(
                s.pins
                    .iter()
                    .filter(|p| p.reference == c.reference)
                    .map(|p| (p, i)),
            );
        }
        pins.sort_by(|a, b| a.0.number.cmp(&b.0.number));
        match classify(c, &pins, given, &mut assumed) {
            Ok(Some((model, nodes))) => parts.push(Part { c, model, nodes }),
            Ok(None) => (),
            Err(why) => {
                not_modelled.push(json!({"reference":c.reference,"value":c.value,"why":why}))
            }
        }
    }
    // Ground nets share node 0. Without one the minus pole of a battery is it.
    let mut grounds: BTreeSet<usize> = (0..nets.len())
        .filter(|&i| review::ground(nets[i]))
        .collect();
    if grounds.is_empty() {
        let battery = parts.iter().find(|p| matches!(p.model, Model::Battery(_)));
        let battery = battery.context(
            "This schematic has no ground. Name one net GND, so that voltages have a reference",
        )?;
        grounds.insert(battery.nodes[1]);
        assumed.push(format!(
            "voltages count from {}, the minus pole of {}",
            nets[battery.nodes[1]], battery.c.reference
        ));
    } else if grounds.len() > 1 {
        let names: Vec<_> = grounds.iter().map(|&i| nets[i]).collect();
        assumed.push(format!("{} are one ground", names.join(", ")));
    }
    let mut count = 0;
    let node: Vec<usize> = (0..nets.len())
        .map(|i| {
            if grounds.contains(&i) {
                return 0;
            }
            count += 1;
            count
        })
        .collect();
    for p in &mut parts {
        for n in &mut p.nodes {
            *n = node[*n]
        }
    }
    // Supplies: what is stated, then what the name of a net says.
    let mut sources: Vec<(usize, f64, String)> = vec![];
    let mut source = |net: usize, volts: f64, name: String| -> Result<()> {
        let n = node[net];
        ensure!(
            n != 0 || volts == 0.,
            "{name} is ground and cannot have {volts} V"
        );
        if n == 0 {
            return Ok(());
        }
        if let Some((_, v, other)) = sources.iter().find(|s| s.0 == n) {
            ensure!(
                (v - volts).abs() < 1e-9,
                "{name} and {other} state two voltages for {}",
                nets[net]
            );
            return Ok(());
        }
        sources.push((n, volts, name));
        Ok(())
    };
    for (name, v) in &given.net_v {
        let i = find(name)?;
        source(i, *v, nets[i].to_owned())?;
    }
    for (name, v) in &given.pin_v {
        source(pin(name)?, *v, name.clone())?;
    }
    let battery = |n: usize| {
        parts
            .iter()
            .any(|p| matches!(p.model, Model::Battery(_)) && p.nodes.contains(&n))
    };
    let stated: BTreeSet<usize> = given
        .net_v
        .keys()
        .map(|n| find(n))
        .chain(given.pin_v.keys().map(|p| pin(p)))
        .collect::<Result<_>>()?;
    for (i, net) in nets.iter().enumerate() {
        if node[i] == 0 || stated.contains(&i) || battery(node[i]) {
            continue;
        }
        if let Some(v) = supply_by_name(net) {
            source(i, v, (*net).to_owned())?;
            assumed.push(format!("{net} holds {v} V, as its name says"));
        } else if review::supply(net) {
            needs.push(format!("the voltage of {net}"));
        }
    }
    let mut loads = vec![];
    for (name, a) in &given.pin_a {
        loads.push((node[pin(name)?], *a, name.clone()));
    }
    ensure!(
        !sources.is_empty() || parts.iter().any(|p| matches!(p.model, Model::Battery(_))),
        "Nothing supplies this circuit yet. State {}",
        if needs.is_empty() {
            "the voltage of its supply net".to_owned()
        } else {
            needs.join(" and ")
        }
    );
    // A net is only worth showing when something joins it to ground.
    let mut known = vec![false; count + 1];
    known[0] = true;
    for s in &sources {
        known[s.0] = true
    }
    loop {
        let before = known.iter().filter(|k| **k).count();
        for p in parts.iter().filter(|p| p.model != Model::Capacitor) {
            if p.nodes.iter().any(|n| known[*n]) {
                for n in &p.nodes {
                    known[*n] = true
                }
            }
        }
        if known.iter().filter(|k| **k).count() == before {
            break;
        }
    }
    // What a chip does on its outputs is not known here. That doubt spreads over
    // the parts behind it, up to a supply or ground.
    let absent: BTreeSet<&str> = not_modelled
        .iter()
        .filter_map(|p| p["reference"].as_str())
        .collect();
    let absent: BTreeSet<&str> = list
        .components
        .iter()
        .map(|c| c.reference.as_str())
        .filter(|r| absent.contains(r))
        .collect();
    let mut driven: Vec<BTreeSet<&str>> = vec![BTreeSet::new(); count + 1];
    let fixed = |n: usize| n == 0 || sources.iter().any(|s| s.0 == n);
    let mut hungry = BTreeSet::new();
    for (i, s) in list.signals.iter().enumerate() {
        for p in s.pins.iter() {
            let Some(r) = absent.get(p.reference.as_str()) else {
                continue;
            };
            let kind = p.electrical_type.split('+').next().unwrap_or_default();
            if kind == "power_in" && node[i] != 0 {
                hungry.insert(*r);
            }
            if !fixed(node[i]) && !matches!(kind, "input" | "power_in" | "no_connect" | "free") {
                driven[node[i]].insert(r);
            }
        }
    }
    loop {
        let mut changed = false;
        for p in parts.iter().filter(|p| p.model != Model::Capacitor) {
            let free: Vec<usize> = p.nodes.iter().copied().filter(|n| !fixed(*n)).collect();
            let all: BTreeSet<&str> = free.iter().flat_map(|n| driven[*n].clone()).collect();
            for n in free {
                changed |= driven[n].len() < all.len();
                driven[n].extend(&all);
            }
        }
        if !changed {
            break;
        }
    }
    let fed = |r: &str| given.pin_a.keys().any(|p| p.split('.').next() == Some(r));
    let hungry: Vec<&str> = hungry.into_iter().filter(|r| !fed(r)).collect();
    if !hungry.is_empty() {
        needs.push(format!("the supply current of {}", hungry.join(", ")));
    }
    Ok(Circuit {
        driven,
        parts,
        nets,
        node,
        sources,
        loads,
        known,
        assumed,
        not_modelled,
        needs,
    })
}

/// Typical power rating of a chip or wired resistor of this size in watt.
fn usual_power(footprint: &str) -> Option<(&'static str, f64)> {
    [
        ("_0201_", 0.05),
        ("_0402_", 0.0625),
        ("_0603_", 0.1),
        ("_0805_", 0.125),
        ("_1206_", 0.25),
        ("_1210_", 0.5),
        ("_2010_", 0.75),
        ("_2512_", 1.),
        ("DIN0204", 0.25),
        ("DIN0207", 0.25),
        ("DIN0309", 0.5),
        ("DIN0411", 1.),
    ]
    .into_iter()
    .find(|(name, _)| footprint.contains(name))
    .map(|(name, w)| (name.trim_matches('_'), w))
}
fn round(v: f64) -> f64 {
    // Smaller values come from the helper resistors.
    if v.abs() < 2e-7 {
        return 0.;
    }
    // Four digits say more than the models know.
    let digits = 10f64.powf(3. - v.abs().log10().floor());
    (v * digits).round() / digits
}
/// A readable number with its unit, such as 9.87 mA.
fn show(v: f64, unit: &str) -> String {
    let (scale, p) = match v.abs() {
        a if a >= 1. || a == 0. => (1., ""),
        a if a >= 1e-3 => (1e3, "m"),
        a if a >= 1e-6 => (1e6, "µ"),
        _ => (1e9, "n"),
    };
    let text = format!("{:.3}", v * scale);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} {p}{unit}")
}

impl Circuit<'_> {
    /// The circuit as text for ngspice. Names are made here from counters, so
    /// nothing of the project can be read as a command.
    pub fn deck(&self) -> String {
        let mut out = String::from("CircuitForge operating point\n");
        for (i, p) in self.parts.iter().enumerate() {
            let n = &p.nodes;
            let _ = match p.model {
                Model::Resistor(ohm) => writeln!(out, "r{i} {} {} {ohm:e}", n[0], n[1]),
                Model::Contact(_) => writeln!(out, "r{i} {} {} {CONTACT:e}", n[0], n[1]),
                Model::Capacitor => Ok(()),
                Model::Battery(v) => writeln!(
                    out,
                    "v{i} b{i} {} dc {v:e}\nr{i} b{i} {} {CONTACT:e}",
                    n[1], n[0]
                ),
                Model::Diode { forward, n: k, rs } => writeln!(
                    out,
                    "d{i} {} {} m{i}\n.model m{i} d(is={:e} n={k} rs={rs})",
                    n[0],
                    n[1],
                    saturation(forward, k, rs)
                ),
                Model::Led { forward } => writeln!(
                    out,
                    "d{i} {} {} m{i}\n.model m{i} d(is={:e} n=2 rs=5)",
                    n[0],
                    n[1],
                    saturation(forward, 2., 5.)
                ),
                Model::Bjt { npn } => writeln!(
                    out,
                    "q{i} {} {} {} m{i}\n.model m{i} {}(is=1e-14 bf=100 vaf=100)",
                    n[0],
                    n[1],
                    n[2],
                    if npn { "npn" } else { "pnp" }
                ),
            };
        }
        for (i, (n, v, _)) in self.sources.iter().enumerate() {
            let _ = writeln!(out, "vs{i} {n} 0 dc {v:e}");
        }
        for (i, (n, a, _)) in self.loads.iter().enumerate() {
            let _ = writeln!(out, "il{i} {n} 0 dc {a:e}");
        }
        // Nets that nothing holds still need an answer.
        for n in 1..self.known.len() {
            let _ = writeln!(out, "rx{n} {n} 0 1e9");
        }
        out.push_str(".options savecurrents\n.op\n.end\n");
        out
    }

    /// Turn the answer of ngspice into results and findings.
    pub fn report(&self, answer: &str) -> Result<Value> {
        let mut values = BTreeMap::new();
        for line in answer.lines() {
            if let Some((name, v)) = line.split_once(" = ")
                && let Ok(v) = v.trim().parse::<f64>()
            {
                values.insert(name.trim().to_ascii_lowercase(), v);
            }
        }
        let trouble = || {
            let said = answer
                .lines()
                .find(|l| {
                    let l = l.to_ascii_lowercase();
                    l.contains("error") || l.contains("singular") || l.contains("converge")
                })
                .unwrap_or("no result");
            format!("ngspice could not calculate this circuit: {}", said.trim())
        };
        let get = |name: String| -> Result<f64> {
            let v = values.get(&name).copied();
            v.filter(|v| v.is_finite()).with_context(trouble)
        };
        // Node names are numbers, which ngspice prints as v(1).
        let volts: Vec<f64> = (0..self.known.len())
            .map(|n| match n {
                0 => Ok(0.),
                _ => get(format!("v({n})")).or_else(|_| get(n.to_string())),
            })
            .collect::<Result<_>>()?;

        let mut findings = vec![];
        let mut rows = vec![];
        let mut supplies = vec![];
        for (i, p) in self.parts.iter().enumerate() {
            let c = p.c;
            let r = &c.reference;
            if !p.nodes.iter().all(|n| self.known[*n]) {
                continue;
            }
            let rating = |key: &str, unit: &str| {
                let v = value::parse(c.properties.get(key)?, unit)?;
                (v > 0.).then_some(v)
            };
            let across = volts[p.nodes[0]] - volts[p.nodes[1]];
            let (kind, v, amps, watts) = match p.model {
                Model::Resistor(ohm) => ("resistor", across, across / ohm, across * across / ohm),
                Model::Contact(what) => {
                    let a = get(format!("@r{i}[i]"))?;
                    (what, across, a, across * a)
                }
                Model::Capacitor => ("capacitor", across, 0., 0.),
                Model::Battery(_) => {
                    // ngspice counts a current into the plus pole.
                    let a = -get(format!("v{i}#branch"))?;
                    ("battery", across, a, 0.)
                }
                Model::Diode { .. } | Model::Led { .. } => {
                    let a = get(format!("@d{i}[id]"))?;
                    let led = matches!(p.model, Model::Led { .. });
                    (if led { "led" } else { "diode" }, across, a, across * a)
                }
                Model::Bjt { .. } => {
                    let (a, b) = (get(format!("@q{i}[ic]"))?, get(format!("@q{i}[ib]"))?);
                    let (ce, be) = (
                        volts[p.nodes[0]] - volts[p.nodes[2]],
                        volts[p.nodes[1]] - volts[p.nodes[2]],
                    );
                    ("transistor", ce, a, (ce * a).abs() + (be * b).abs())
                }
            };
            let watts = watts.abs();
            let mut say = |kind: &str, message: String, more: Value| {
                let mut f = json!({"kind":kind,"reference":r,"message":message});
                for (k, v) in more.as_object().into_iter().flatten() {
                    f[k.as_str()] = v.clone();
                }
                findings.push(f);
            };
            if let Model::Battery(volts) = p.model {
                supplies.push(
                    json!({"supply":r,"v":volts,"a":round(amps),"power_w":round(volts * amps)}),
                );
                if amps > SHORT_A {
                    say(
                        "short_circuit",
                        format!(
                            "{r} would have to give {}. Look for a short circuit or a resistor that is too small.",
                            show(amps, "A")
                        ),
                        json!({"current_a":round(amps)}),
                    );
                }
                continue;
            }
            let doubt: BTreeSet<&str> = p
                .nodes
                .iter()
                .flat_map(|n| self.driven[*n].iter().copied())
                .collect();
            let mut row = json!({"reference":r,"kind":kind,"v":round(v),"a":round(amps),"power_w":round(watts)});
            if !doubt.is_empty() {
                row["depends_on"] = json!(doubt);
            }
            rows.push(row);
            // Power
            let stated = rating("Power", "W");
            let usual = usual_power(&c.footprint).filter(|_| kind == "resistor");
            if let Some(limit) = stated.filter(|l| watts > *l) {
                say(
                    "over_rating",
                    format!(
                        "{r} turns {} into heat but is rated {}. Choose a larger part or another value.",
                        show(watts, "W"),
                        show(limit, "W")
                    ),
                    json!({"power_w":round(watts),"rated_w":limit}),
                );
            } else if let Some((size, limit)) =
                usual.filter(|(_, l)| stated.is_none() && watts > *l)
            {
                say(
                    "over_rating",
                    format!(
                        "{r} turns {} into heat. Resistors of size {size} are mostly rated {}. State its Power rating, or choose a larger part.",
                        show(watts, "W"),
                        show(limit, "W")
                    ),
                    json!({"power_w":round(watts),"usual_w":limit}),
                );
            }
            // Voltage
            if let Some(limit) = rating("Voltage", "V").filter(|l| v.abs() > *l) {
                say(
                    "over_rating",
                    format!(
                        "{r} has {} across it but is rated {}.",
                        show(v.abs(), "V"),
                        show(limit, "V")
                    ),
                    json!({"voltage_v":round(v),"rated_v":limit}),
                );
            }
            // Current
            let limit = rating("Current", "A");
            if let Some(limit) = limit.filter(|l| amps.abs() > *l) {
                say(
                    "over_rating",
                    format!(
                        "{r} carries {} but is rated {}.",
                        show(amps.abs(), "A"),
                        show(limit, "A")
                    ),
                    json!({"current_a":round(amps),"rated_a":limit}),
                );
            } else if kind == "led" && limit.is_none() && amps > LED_A * 1.02 {
                say(
                    "over_rating",
                    format!(
                        "{r} gets {}. Small LEDs are mostly rated 20 mA. Use a larger series resistor, or state its Current rating.",
                        show(amps, "A")
                    ),
                    json!({"current_a":round(amps),"usual_a":LED_A}),
                );
            }
            // Polarity
            if kind == "led" && v < -0.5 {
                say(
                    "reversed",
                    format!(
                        "{r} is the wrong way round: {} across it in reverse, so it stays dark.",
                        show(-v, "V")
                    ),
                    json!({"voltage_v":round(v)}),
                );
            }
            let symbol = c.library.to_ascii_lowercase();
            let polar = (symbol.contains("polarized") && !symbol.contains("unpolarized"))
                || symbol.ends_with("_cp")
                || symbol.contains(":cp");
            if kind == "capacitor" && polar && v < -0.1 {
                say(
                    "reversed",
                    format!(
                        "{r} is polarized and has {} the wrong way round. Turn it.",
                        show(-v, "V")
                    ),
                    json!({"voltage_v":round(v)}),
                );
            }
        }
        for (i, (_, v, name)) in self.sources.iter().enumerate() {
            let a = -get(format!("vs{i}#branch"))?;
            supplies.push(json!({"supply":name,"v":v,"a":round(a),"power_w":round(v * a)}));
            if a.abs() > SHORT_A {
                findings.push(json!({"kind":"short_circuit","net":name,"current_a":round(a),"message":format!(
                    "{name} would have to give {}. Look for a short circuit or a resistor that is too small.", show(a.abs(), "A")
                )}));
            }
        }
        let mut nets = vec![];
        let mut floating = vec![];
        for (i, name) in self.nets.iter().enumerate() {
            if name.is_empty() || name.starts_with("unconnected-") {
                continue;
            }
            if self.known[self.node[i]] {
                let n = self.node[i];
                let mut row = json!({"net":name,"v":round(volts[n])});
                if !self.driven[n].is_empty() {
                    row["depends_on"] = json!(self.driven[n]);
                }
                nets.push(row)
            } else {
                floating.push(*name)
            }
        }
        let loads: Vec<_> = self
            .loads
            .iter()
            .map(|l| json!({"pin":l.2,"a":l.1}))
            .collect();
        Ok(json!({
            "supplies":supplies,"nets":nets,"parts":rows,"loads":loads,"findings":findings,
            "assumed":self.assumed,"not_modelled":self.not_modelled,"needs":self.needs,"unknown_nets":floating,
            "note":"Estimates for the circuit at rest at 27 °C with simple models. Parts in not_modelled do nothing here unless it is stated, so a value with depends_on is only right when that part leaves its pin alone. Compare important values with the datasheets."
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn list(parts: &[(&str, &str, &str, &str)], nets: &[(&str, &str)]) -> Netlist {
        let comps: String = parts
            .iter()
            .map(|(r, lib, value, more)| {
                let (l, p) = lib.split_once(':').unwrap();
                format!(r#"(comp (ref "{r}")(value "{value}")(libsource (lib "{l}")(part "{p}")(description "")){more})"#)
            })
            .collect();
        let nets: String = nets
            .iter()
            .map(|(name, pins)| {
                let nodes: String = pins
                    .split(' ')
                    .map(|p| {
                        let mut f = p.split('.');
                        let (r, n) = (f.next().unwrap(), f.next().unwrap());
                        format!(
                            r#"(node (ref "{r}")(pin "{n}")(pinfunction "{}")(pintype "passive"))"#,
                            f.next().unwrap_or("")
                        )
                    })
                    .collect();
                format!(r#"(net (name "{name}"){nodes})"#)
            })
            .collect();
        resolved(&format!(
            "(export (version E)(design (sheet (name /)))(components {comps})(nets {nets}))"
        ))
        .unwrap()
    }
    fn led(value: &str) -> Netlist {
        list(
            &[
                ("BT1", "CircuitForge:Battery", "3V", ""),
                ("SW1", "Switch:SW_Push", "Push", ""),
                (
                    "R1",
                    "Device:R",
                    value,
                    r#"(property (name "Power")(value "100mW"))"#,
                ),
                ("D1", "Device:LED", "Red", ""),
                ("U1", "MCU:Chip", "Chip", ""),
            ],
            &[
                ("VB", "BT1.1 SW1.1"),
                ("A", "SW1.2 R1.1"),
                ("B", "R1.2 D1.2.A"),
                ("M", "BT1.2 D1.1.K U1.1"),
                ("X", "U1.2"),
            ],
        )
    }
    #[test]
    fn writes_a_circuit_and_names_every_assumption() -> Result<()> {
        let n = led("330");
        let c = circuit(&n, &Conditions::default())?;
        let deck = c.deck();
        assert!(deck.contains("dc 3e0"), "{deck}");
        assert!(deck.contains("3.3e2"), "{deck}");
        assert!(
            !deck.contains("Push") && !deck.contains("Chip"),
            "no text of the project"
        );
        for part in [
            "SW1 is closed",
            "D1 has 1.9 V at 10 mA",
            "minus pole of BT1",
        ] {
            assert!(
                c.assumed.iter().any(|a| a.contains(part)),
                "{part}: {:?}",
                c.assumed
            );
        }
        assert_eq!(c.not_modelled[0]["reference"], "U1");
        let open = Conditions {
            open: ["SW1".to_owned()].into(),
            ..Default::default()
        };
        assert!(
            !circuit(&n, &open)?
                .assumed
                .iter()
                .any(|a| a.contains("SW1"))
        );
        Ok(())
    }
    #[test]
    fn judges_the_answer_by_ratings() -> Result<()> {
        // Nodes: VB 1, A 2, B 3, X 4. Parts: BT1 0, SW1 1, R1 2, D1 3.
        let answer = |b: f64, a: f64| {
            format!(
                "v(1) = 3\nv(2) = 3\nv(3) = {b}\nv(4) = 0\n@r1[i] = {a}\n@d3[id] = {a}\nv0#branch = -{a}\n"
            )
        };
        let small = led("10");
        let v = circuit(&small, &Conditions::default())?.report(&answer(1.9, 0.11))?;
        let kinds: Vec<_> = v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["reference"].as_str().unwrap(),
                    f["kind"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(kinds, [("R1", "over_rating"), ("D1", "over_rating")], "{v}");
        assert_eq!(v["unknown_nets"], json!(["X"]));
        assert!(v["nets"][0]["depends_on"].is_null(), "{v}");
        let good = led("330");
        let v = circuit(&good, &Conditions::default())?.report(&answer(1.85, 0.0035))?;
        assert_eq!(v["findings"], json!([]));
        assert_eq!(v["supplies"][0]["a"], 0.0035);
        let error = circuit(&good, &Conditions::default())?.report("Error: singular matrix");
        assert!(error.unwrap_err().to_string().contains("singular"));
        Ok(())
    }
    #[test]
    fn supplies_come_from_names_or_the_user() -> Result<()> {
        let n = list(
            &[("R1", "Device:R", "1k", ""), ("R2", "Device:R", "1k", "")],
            &[("+5V", "R1.1"), ("/OUT", "R1.2 R2.1"), ("GND", "R2.2")],
        );
        let c = circuit(&n, &Conditions::default())?;
        assert_eq!(c.sources, [(1, 5., "+5V".to_owned())]);
        let stated = |v: Value| circuit(&n, &serde_json::from_value(v).unwrap()).map(|c| c.sources);
        assert_eq!(stated(json!({"net_v":{"+5V":4.5}}))?[0].1, 4.5);
        assert!(stated(json!({"net_v":{"GND":1}})).is_err());
        assert!(stated(json!({"pin_v":{"R9.1":1}})).is_err());
        let bare = list(
            &[("R1", "Device:R", "1k", "")],
            &[("VBUS", "R1.1"), ("GND", "R1.2")],
        );
        let error = circuit(&bare, &Conditions::default()).err().unwrap();
        assert!(error.to_string().contains("the voltage of VBUS"), "{error}");
        // A chip may drive the middle, so what follows from it is in doubt.
        let chip = list(
            &[
                ("R1", "Device:R", "1k", ""),
                ("R2", "Device:R", "1k", ""),
                ("U1", "MCU:Chip", "Chip", ""),
            ],
            &[("+5V", "R1.1"), ("M", "R1.2 R2.1 U1.1"), ("GND", "R2.2")],
        );
        let c = circuit(&chip, &Conditions::default())?;
        let v = c.report("v(1) = 5\nv(2) = 2.5\nvs0#branch = -2.5e-3")?;
        assert_eq!(v["nets"][1]["depends_on"], json!(["U1"]), "{v}");
        assert!(v["nets"][0]["depends_on"].is_null());
        assert_eq!(v["parts"][0]["depends_on"], json!(["U1"]));
        // A name that only contains a voltage is no supply.
        assert_eq!(supply_by_name("/3V3_EN"), None);
        assert_eq!(supply_by_name("/PSU/+3V3"), Some(3.3));
        Ok(())
    }
}
