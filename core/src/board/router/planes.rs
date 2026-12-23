//! Dedicated power and ground planes. A plane reserves its copper layer for
//! one net (or, with regions, splits it between nets), removes that net from
//! track routing, fans each of its pads out to a through via and emits a
//! KiCad zone that KiCad fills during validation. Planes run before the
//! general router so fanouts get first choice of space next to their pads.
use super::*;
use crate::board::{Islands, PadConnection, Zone};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Plane {
    pub net: String,
    pub layer: String,
    /// Optional split-plane region. Without one the plane covers the board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<Vec<[i64; 2]>>,
}

pub(super) struct Plan {
    pub nets: BTreeSet<u16>,
    /// Pad-to-plane connections, routed as jobs inside the rip-up passes.
    pub fans: Vec<Fan>,
    pub zones: Vec<Zone>,
    rows: Vec<Value>,
    auto: bool,
    adopted: usize,
}
pub(super) struct Fan {
    pub net: u16,
    layer: usize,
    plane: usize,
    pub sites: Vec<usize>,
    pub center: Pt,
}
impl Fan {
    /// Short escape from the pad to a through via landing on the plane layer.
    pub fn route(
        &self,
        g: &Grid,
        cells: &[Cell],
        search: &mut Search,
    ) -> Result<Option<Vec<usize>>> {
        let (net, l) = (self.net, self.layer);
        for radius in [1_000_000, 2_000_000, 3_500_000] {
            let dst: Vec<usize> = g
                .rect(self.center, self.center, radius)
                .filter(|&i| cells[i].track[l] == net && accepts(cells[i].via, net))
                .map(|i| l * g.n + i)
                .collect();
            if dst.is_empty() {
                continue;
            }
            let Some(path) = search.find(g, cells, net, &self.sites, &dst, 11)? else {
                continue;
            };
            // Exactly one end may sit on the plane layer: no plane tracks.
            if path.iter().filter(|&&v| v / g.n == l).count() == 1 {
                return Ok(Some(path));
            }
        }
        Ok(None)
    }
}
impl Plan {
    pub fn report(&self, routed: &[bool]) -> Value {
        let mut rows = self.rows.clone();
        for (fan, &ok) in self.fans.iter().zip(routed) {
            let row = &mut rows[fan.plane];
            let key = if ok { "fanouts" } else { "missed" };
            row[key] = json!(row[key].as_u64().unwrap_or(0) + 1);
        }
        json!({"auto":self.auto,"adopted_pours":self.adopted,"planes":rows,"new_zones":self.zones.len()})
    }
}

fn ground(name: &str) -> bool {
    let n = name.trim_start_matches('/').to_ascii_uppercase();
    n.starts_with("GND") || matches!(n.as_str(), "AGND" | "DGND" | "PGND" | "VSS" | "0V")
}
fn power(name: &str, class: &str) -> bool {
    let n = name.trim_start_matches('/').to_ascii_uppercase();
    name.starts_with('+')
        || [
            "VCC", "VDD", "VBUS", "VSYS", "VBAT", "VIN", "3V3", "5V", "1V8", "12V",
        ]
        .iter()
        .any(|k| n.contains(k))
        || class.to_ascii_lowercase().contains("pow")
        || class.to_ascii_lowercase().contains("pwr")
}

pub(super) struct Planner<'a> {
    pub g: &'a Grid,
    pub d: &'a Design,
    pub ids: &'a BTreeMap<String, u16>,
    pub names: &'a [String],
    pub pads: &'a [Pin],
    pub reached: &'a BTreeSet<usize>,
}

impl Planner<'_> {
    fn auto(&self, rules: &Constraints, taken: &BTreeSet<usize>) -> Vec<Plane> {
        let (g, d) = (self.g, self.d);
        let blocked: BTreeSet<&str> = rules.pairs.iter().map(|p| p.layer.as_str()).collect();
        let inner = g.layers - 2;
        if inner == 0 {
            return vec![];
        }
        // Inner layers next to the outer signal layers first.
        let mut layers: Vec<usize> = vec![2];
        if inner > 1 {
            layers.push(g.layers - 1);
        }
        layers.extend(3..g.layers - 1);
        layers.retain(|l| !taken.contains(l) && !blocked.contains(LAYERS[*l]));
        let mut out = vec![];
        // Adopt existing pours on inner layers first.
        for p in &d.pours {
            if let Some(l) = layers.iter().position(|&l| LAYERS[l] == p.layer)
                && self.ids.contains_key(&p.net)
            {
                out.push(Plane {
                    net: p.net.clone(),
                    layer: p.layer.clone(),
                    region: None,
                });
                layers.remove(l);
            }
        }
        let count = if inner <= 2 { inner } else { inner / 2 }.min(layers.len() + out.len());
        let pads = |n: &str| d.pads.iter().filter(|p| p.net == n).count();
        let mut nets: Vec<&String> = self
            .names
            .iter()
            .filter(|n| !out.iter().any(|p| &p.net == *n))
            .filter(|n| ground(n) || power(n, &class(d, n).name))
            .collect();
        nets.sort_by_key(|n| (Reverse(ground(n)), Reverse(pads(n)), n.as_str()));
        for (net, l) in nets.into_iter().zip(layers) {
            if out.len() >= count {
                break;
            }
            out.push(Plane {
                net: net.clone(),
                layer: LAYERS[l].into(),
                region: None,
            });
        }
        out
    }

    pub fn plan(&self, rules: &Constraints, cells: &mut Planes) -> Result<Plan> {
        let (g, d) = (self.g, self.d);
        let mut planes = rules.planes.clone();
        let layer_of = |name: &str| -> Result<usize> {
            LAYERS[..g.layers]
                .iter()
                .position(|&l| l == name)
                .with_context(|| format!("plane layer {name} is not in the copper stack"))
        };
        let explicit: BTreeSet<usize> = planes
            .iter()
            .map(|p| layer_of(&p.layer))
            .collect::<Result<_>>()?;
        if rules.auto_planes {
            planes.extend(self.auto(rules, &explicit));
        }
        // An existing pour on an inner layer is a plane: its net connects
        // through the fill, so it is never routed with tracks there again.
        let mut adopted = 0;
        for pour in &d.pours {
            let l = layer_of(&pour.layer)?;
            if l >= 2
                && self.ids.contains_key(&pour.net)
                && !planes.iter().any(|p| p.layer == pour.layer)
            {
                planes.push(Plane {
                    net: pour.net.clone(),
                    layer: pour.layer.clone(),
                    region: None,
                });
                adopted += 1;
            }
        }
        let mut plan = Plan {
            nets: BTreeSet::new(),
            fans: vec![],
            zones: vec![],
            rows: vec![],
            auto: rules.auto_planes,
            adopted,
        };
        if planes.is_empty() {
            return Ok(plan);
        }
        ensure!(planes.len() <= 16, "at most 16 planes");
        let mut by_layer = BTreeMap::<usize, Vec<&Plane>>::new();
        for p in &planes {
            ensure!(
                self.ids.contains_key(&p.net),
                "plane net {} needs at least two pads",
                p.net
            );
            ensure!(
                !rules.pairs.iter().any(|q| q.layer == p.layer),
                "{} carries a differential pair trunk and cannot be a plane",
                p.layer
            );
            ensure!(
                !rules.lengths.iter().any(|q| q.net == p.net)
                    && !rules.pairs.iter().any(|q| {
                        [&q.positive, &q.negative].iter().any(|ends| {
                            ends.iter().any(|t| {
                                d.pads
                                    .iter()
                                    .any(|pad| &pad.terminal == t && pad.net == p.net)
                            })
                        })
                    }),
                "plane net {} also has a length or pair constraint",
                p.net
            );
            by_layer.entry(layer_of(&p.layer)?).or_default().push(p);
        }
        for (&l, list) in &by_layer {
            ensure!(
                list.len() == 1 && list[0].region.is_none()
                    || list.iter().all(|p| p.region.is_some()),
                "split planes on {} need a region for every net",
                LAYERS[l]
            );
        }
        let bbox = vec![d.low, [d.high[0], d.low[1]], d.high, [d.low[0], d.high[1]]];
        let mut zones = vec![];
        for (k, p) in planes.iter().enumerate() {
            let existing = d.pours.iter().any(|z| z.net == p.net && z.layer == p.layer);
            let zone = Zone {
                net: p.net.clone(),
                layer: p.layer.clone(),
                outline: p.region.clone().unwrap_or_else(|| bbox.clone()),
                clearance_nm: class(d, &p.net).clearance,
                min_thickness_nm: 250_000,
                pad_connection: PadConnection::Thermal,
                thermal_gap_nm: 300_000,
                thermal_bridge_nm: 400_000,
                priority: if p.region.is_some() { k as u32 } else { 0 },
                islands: Islands::Remove,
                name: Some(format!("{} plane", p.net)).filter(|n| n.chars().count() <= 64),
            };
            zone.check()?;
            zones.push((existing, zone));
        }
        crate::board::zone::conflicts(&zones.iter().map(|z| z.1.clone()).collect::<Vec<_>>())?;
        // Reserve each plane layer for its net(s). Free cells only: pads and
        // walls already present keep their owners; KiCad's fill clears them.
        for (&l, list) in &by_layer {
            for i in 0..g.n {
                let p = g.xy(i);
                let Some(owner) = list.iter().find(|q| {
                    q.region
                        .as_ref()
                        .is_none_or(|r| crate::board::outline::inside(p, r))
                }) else {
                    continue;
                };
                let net = self.ids[&owner.net];
                for plane in cells.iter_mut() {
                    let c = &mut plane[i].track[l];
                    if *c == 0 {
                        *c = net
                    }
                }
            }
        }
        for (index, p) in planes.iter().enumerate() {
            let net = self.ids[&p.net];
            let l = layer_of(&p.layer)?;
            plan.nets.insert(net);
            let (mut direct, mut preserved) = (0, 0);
            for pin in self.pads.iter().filter(|q| q.net == net) {
                let pad = &d.pads[pin.pad.unwrap()];
                if pad.mask & (1 << l) != 0 {
                    direct += 1;
                } else if self.reached.contains(&pin.pad.unwrap()) {
                    preserved += 1;
                } else {
                    plan.fans.push(Fan {
                        net,
                        layer: l,
                        plane: index,
                        sites: pin.sites.clone(),
                        center: pad.center,
                    });
                }
            }
            plan.rows.push(json!({"net":p.net,"layer":p.layer,"split":p.region.is_some(),"direct_pads":direct,"preserved_pads":preserved,"fanouts":0,"missed":0}));
        }
        for (existing, z) in zones {
            if !existing {
                plan.zones.push(z)
            }
        }
        Ok(plan)
    }
}
